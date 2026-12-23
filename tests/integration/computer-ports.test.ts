import { afterEach, expect, test } from "bun:test";
import { createHash, randomBytes } from "node:crypto";
import { connect, createServer } from "node:net";
import { join } from "node:path";
import type { ComputersState } from "../../shared/computers";
import { selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema } from "../../shared/remote";
import { cleanupDaemons, tempDirectory, testDaemon, waitFor } from "../helpers/daemon";

const closing: (() => void)[] = [];
afterEach(async () => {
  for (const close of closing.splice(0)) close();
  await cleanupDaemons();
});

async function computer(name: string) {
  const profile = await tempDirectory(`flecten-${name}-`);
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port ?? 0;
  await probe.stop(true);
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  selectProject(profile, await tempDirectory(`flecten-${name}-project-`));
  const env = { PATH: process.env.PATH, HOME: profile, FLECTEN_TELEMETRY: "0" };
  const started = await testDaemon({ profile, port: 0, env });
  return { ...started, port, url: `http://127.0.0.1:${port}` };
}

async function pair() {
  const peer = await computer("peer");
  const hub = await computer("hub");
  const pairing = await fetch(`${peer.daemon.record.url}/v1/remote/pairings`, {
    method: "POST",
    headers: { authorization: `Bearer ${peer.daemon.record.token}` },
  });
  const { code } = RemotePairingSchema.parse(await pairing.json());
  const { id: workspace } = await hub.client.open(await tempDirectory("flecten-control-"));
  const ask = async (command: Record<string, unknown>) =>
    (await hub.client.call("POST", `/v1/workspaces/${workspace}/commands`, command)) as Record<
      string,
      unknown
    >;
  const added = await ask({ type: "computers.pair", url: `${peer.url}/pair#code=${code}` });
  expect(added).toMatchObject({ ok: true, computer: { status: "online" } });
  const id = (added.computer as { id: string }).id;
  return { peer, hub, id, ask };
}

test("an HTTP server there answers here, and a large download arrives intact", async () => {
  const { peer, id, ask } = await pair();
  const big = randomBytes(20 * 1024 * 1024);
  const app = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch: async (request) =>
      request.method === "POST"
        ? new Response(await request.bytes())
        : new Response(request.url.endsWith("/big") ? big : "hello from there"),
  });
  closing.push(() => void app.stop(true));
  const port = app.port ?? 0;

  if (process.platform === "linux") {
    const { ports } = (await ask({ type: "computers.ports", id })) as {
      ports: { port: number; program: string | null; cwd: string | null }[];
    };
    expect(ports.find((entry) => entry.port === port)).toMatchObject({ cwd: process.cwd() });
    const own = [Number(new URL(peer.daemon.record.url).port), peer.port];
    expect(ports.filter((entry) => own.includes(entry.port))).toEqual([]);
  }

  const { local } = (await ask({ type: "computers.ports.open", id, port })) as { local: number };
  // Both daemons of the test share one machine, so the same number is taken.
  expect(local).not.toBe(port);
  const url = `http://127.0.0.1:${local}`;
  expect(await (await fetch(url)).text()).toBe("hello from there");
  const hash = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");
  expect(hash(await (await fetch(`${url}/big`)).bytes())).toBe(hash(big));
  const echoed = await fetch(url, { method: "POST", body: big });
  expect(hash(await echoed.bytes())).toBe(hash(big));

  const listed = await ask({ type: "computers.ports", id });
  expect(
    (listed.ports as object[]).find((e) => (e as { port: number }).port === port),
  ).toMatchObject({ local });
  expect(await ask({ type: "computers.ports.close", id, port })).toMatchObject({ ok: true });
  await expect(fetch(url)).rejects.toThrow();
}, 30_000);

test("half closing works, the management port is refused and an offline computer fails fast", async () => {
  const { peer, id, ask, hub } = await pair();
  // Answers only after the client finished sending.
  const reader = createServer({ allowHalfOpen: true }, (socket) => {
    let text = "";
    socket.on("data", (chunk) => {
      text += chunk;
    });
    socket.on("end", () => socket.end(`got ${text}`));
  });
  await new Promise<void>((done) => reader.listen(0, "127.0.0.1", done));
  closing.push(() => reader.close());
  const address = reader.address();
  const port = typeof address === "object" && address ? address.port : 0;

  const exchange = (local: number) =>
    new Promise<string>((resolve, reject) => {
      const socket = connect({ port: local, host: "127.0.0.1", allowHalfOpen: true }, () =>
        socket.end("everything"),
      );
      let answer = "";
      socket.on("data", (chunk) => {
        answer += chunk;
      });
      socket.on("close", () => resolve(answer));
      socket.on("error", reject);
    });
  const forward = async (target: number) =>
    ((await ask({ type: "computers.ports.open", id, port: target })) as { local: number }).local;
  const local = await forward(port);
  expect(await exchange(local)).toBe("got everything");

  const management = Number(new URL(peer.daemon.record.url).port);
  expect(await exchange(await forward(management)).catch(() => "")).toBe("");

  await peer.daemon.stop();
  await waitFor(async () => {
    const { computers } = (await ask({ type: "computers.list" })) as unknown as ComputersState;
    return computers[0]?.status !== "online";
  });
  const started = performance.now();
  expect(await exchange(local).catch(() => "")).toBe("");
  expect(performance.now() - started).toBeLessThan(2_000);
  expect(hub.daemon.record.url).toBeTruthy();
}, 30_000);
