import { afterEach, expect, test } from "bun:test";
import { mkdir, readdir, readFile, realpath, stat } from "node:fs/promises";
import { connect, createServer, type Socket } from "node:net";
import { join } from "node:path";
import type { ComputersState } from "../../shared/computers";
import { selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema } from "../../shared/remote";
import { LedStore } from "../../src/computers/led-store";
import { ways } from "../../src/computers/routes";
import { ComputerStore } from "../../src/computers/store";
import { setSecretBackend } from "../../src/config/secrets";
import type { DaemonOptions } from "../../src/daemon/daemon";
import { WorkspaceReplySchema } from "../../src/daemon/schema";
import {
  cleanupDaemons,
  openSocket,
  type TestDaemon,
  tempDirectory,
  testDaemon,
  waitFor,
} from "../helpers/daemon";

const servers: (() => void)[] = [];
afterEach(async () => {
  await cleanupDaemons();
  for (const stop of servers.splice(0)) stop();
  setSecretBackend(undefined);
});

async function freePort() {
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port ?? 0;
  await probe.stop(true);
  return port;
}

/** One way to a computer: a TCP forwarder that can be cut and brought back. */
async function way(target: number) {
  const sockets = new Set<Socket>();
  let cut = false;
  const server = createServer((from) => {
    if (cut) return void from.destroy();
    const to = connect(target, "127.0.0.1");
    for (const [socket, other] of [
      [from, to],
      [to, from],
    ] as const) {
      sockets.add(socket);
      socket.pipe(other);
      socket.on("error", () => undefined);
      socket.on("close", () => {
        sockets.delete(socket);
        other.destroy();
      });
    }
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("no proxy port");
  const down = () => {
    cut = true;
    for (const socket of sockets) socket.destroy();
  };
  servers.push(() => {
    down();
    server.close();
  });
  return {
    url: `http://127.0.0.1:${address.port}`,
    down,
    up: () => {
      cut = false;
    },
  };
}

async function computer(
  name: string,
  port: number,
  network?: DaemonOptions["network"],
  prepare?: (profile: string) => Promise<unknown>,
) {
  const profile = await realpath(await tempDirectory(`flecten-${name}-`));
  const project = join(profile, "work");
  await mkdir(project);
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  await prepare?.(profile);
  selectProject(profile, project);
  const env = {
    PATH: process.env.PATH,
    HOME: profile,
    FLECTEN_TELEMETRY: "0",
    FLECTEN_NO_REPO_MAP: "1",
  };
  const started = await testDaemon({ profile, port: 0, env, ...(network ? { network } : {}) });
  return { ...started, project };
}

async function asker(hub: TestDaemon) {
  const folder = await tempDirectory("flecten-control-");
  const { id } = await hub.client.open(folder);
  const ask = async (command: Record<string, unknown>) =>
    (await hub.client.call("POST", `/v1/workspaces/${id}/commands`, command)) as Record<
      string,
      unknown
    >;
  const state = async () => (await ask({ type: "computers.list" })) as unknown as ComputersState;
  const listed = async () => {
    const [only] = (await state()).computers;
    if (!only) throw new Error("no computer");
    return only;
  };
  return { ask, state, listed, control: id };
}

/** A hub that added a peer over `first`; the peer tells `told` as its own addresses. */
async function pair(
  told: (port: number) => Promise<string>,
  hubNetwork?: (spare: string) => DaemonOptions["network"],
  preparePeer?: (profile: string) => Promise<unknown>,
) {
  const port = await freePort();
  const spare = await told(port);
  const peer = await computer("peer", port, { addresses: () => [spare] }, preparePeer);
  const hub = await computer("hub", await freePort(), hubNetwork?.(spare));
  const first = await way(port);
  const control = await asker(hub);
  const response = await fetch(`${peer.daemon.record.url}/v1/remote/pairings`, {
    method: "POST",
    headers: { authorization: `Bearer ${peer.daemon.record.token}` },
  });
  const { code } = RemotePairingSchema.parse(await response.json());
  const added = await control.ask({
    type: "computers.pair",
    url: `${first.url}/pair#code=${code}`,
  });
  expect(added).toMatchObject({ ok: true, computer: { status: "online" } });
  const id = (added.computer as { id: string }).id;
  return { peer, hub, first, id, ...control };
}

async function chat(hub: TestDaemon, cwd: string, location: string) {
  const reply = await hub.client.call("POST", "/v1/workspaces", { cwd, location });
  const socket = await openSocket(
    hub.daemon.record,
    WorkspaceReplySchema.parse(reply).workspace.id,
  );
  const say = async (text: string) => {
    socket.send({ type: "status", requestId: text, fake: "emit", text, count: 1 });
    await socket.next((frame) => frame.message.requestId === text, 15_000);
  };
  const texts = () =>
    socket.frames.flatMap((frame) =>
      frame.message.type === "message.delta" ? [frame.message.text] : [],
    );
  return { socket, say, texts };
}

const active = (state: { routes: { active: boolean; learned: boolean }[] }) =>
  state.routes.find((route) => route.active);

test("a dead way is replaced by a told one and the chat keeps its events", async () => {
  setSecretBackend("file");
  let spare: Awaited<ReturnType<typeof way>> | undefined;
  const config = {
    useDefaults: false,
    provider: "near",
    model: "small",
    providers: {
      near: { protocol: "openai-chat", baseUrl: "http://127.0.0.1:1/v1", models: { small: {} } },
    },
  };
  const { peer, hub, first, id, state, listed } = await pair(
    async (port) => {
      spare = await way(port);
      return spare.url;
    },
    undefined,
    (profile) => Bun.write(join(profile, "flecten.config.json"), JSON.stringify(config)),
  );
  await waitFor(async () => (await listed()).routes.length === 2);
  expect(active(await listed())).toMatchObject({ learned: false, kind: "local" });
  await waitFor(async () => {
    const { self, computers } = await state();
    return Boolean(self.load && computers[0]?.load && computers[0].models);
  });
  expect(await listed()).toMatchObject({
    models: ["near/small"],
    features: ["move", "ports", "load", "chats"],
  });
  const { say, texts } = await chat(hub, peer.project, id);
  await say("a");
  first.down();
  await say("b");
  await waitFor(async () => active(await listed())?.learned === true);
  await say("c");
  expect(texts()).toEqual(["a-0", "b-0", "c-0"]);
}, 40_000);

test("an impostor at a told address is asked for a proof and never gets the secret", async () => {
  const seen: { path: string; cookie: string | null }[] = [];
  const impostor = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch(request) {
      seen.push({ path: new URL(request.url).pathname, cookie: request.headers.get("cookie") });
      return Response.json({ proof: "0".repeat(64) });
    },
  });
  servers.push(() => void impostor.stop(true));
  const { first, listed } = await pair(async () => `http://127.0.0.1:${impostor.port}`);
  await waitFor(async () => (await listed()).routes.length === 2);
  first.down();
  await waitFor(() => seen.length >= 2, 10_000);
  expect(seen.every((request) => request.path === "/api/proof" && request.cookie === null)).toBe(
    true,
  );
  expect((await listed()).status).not.toBe("online");
}, 30_000);

test("a better way takes over without the computer going offline", async () => {
  let spare: Awaited<ReturnType<typeof way>> | undefined;
  const { peer, hub, first, id, listed, control } = await pair(
    async (port) => {
      spare = await way(port);
      spare.down();
      return spare.url;
    },
    (better) => ({ betterMs: 200, kind: (url) => (url === better ? "local" : "internet") }),
  );
  const watching = await openSocket(hub.daemon.record, control);
  const { say, texts } = await chat(hub, peer.project, id);
  await say("a");
  spare?.up();
  await waitFor(async () => active(await listed())?.learned === true);
  first.down();
  await say("b");
  expect(texts()).toEqual(["a-0", "b-0"]);
  const statuses = watching.frames.flatMap((frame) =>
    frame.message.type === "computers.changed"
      ? (frame.message as unknown as ComputersState).computers.map((entry) => entry.status)
      : [],
  );
  expect(statuses.filter((status) => status !== "online")).toEqual([]);
}, 30_000);

test("a secret paired over https or SSH never travels over plain http", () => {
  const base = {
    id: "pc_0000000000000000",
    name: "studio",
    named: false,
    deviceId: "dev_1",
    version: null,
    platform: null,
    lastSeenAt: null,
    addresses: ["http://192.168.1.5:4318", "https://studio.tail.ts.net:8443"],
  };
  const urls = (route: Parameters<typeof ways>[0]["route"]) =>
    ways({ ...base, route }).map((entry) =>
      entry.route.kind === "link" ? entry.route.url : "ssh",
    );
  expect(urls({ kind: "link", url: "https://studio.example.com" })).toEqual([
    "https://studio.tail.ts.net:8443",
    "https://studio.example.com",
  ]);
  expect(urls({ kind: "ssh", host: "studio", port: 4318 })).toEqual([
    "https://studio.tail.ts.net:8443",
    "ssh",
  ]);
  expect(urls({ kind: "link", url: "http://studio.local:4318" })).toContain(
    "http://192.168.1.5:4318",
  );
});

test("an old list loads, and a sleeping computer of the local network is woken", async () => {
  const id = "pc_0000000000000000";
  const old = {
    id,
    name: "studio",
    named: true,
    route: { kind: "link", url: "http://127.0.0.1:1" },
    deviceId: "dev_1",
    version: "0.2.0",
    platform: "linux",
    lastSeenAt: null,
  };
  const save = async (profile: string, entry: object) => {
    await Bun.write(join(profile, "computers/computers.json"), JSON.stringify([entry]), {
      createPath: true,
    });
    await Bun.write(join(profile, "computers/secrets.json"), JSON.stringify({ [id]: "dev_1.key" }));
  };
  const before = await tempDirectory("flecten-old-");
  await save(before, old);
  const store = new ComputerStore(before, () => undefined);
  expect(store.entries()[0]?.saved).toMatchObject(old);
  await store.stop();

  const sent: { packet: Buffer; address: string; port: number }[] = [];
  const hub = await computer(
    "hub",
    await freePort(),
    { send: async (packet, address, port) => void sent.push({ packet, address, port }) },
    (profile) =>
      save(profile, {
        ...old,
        macs: ["aa:bb:cc:dd:ee:ff"],
        last: { kind: "lan", key: "http://127.0.0.1:1" },
      }),
  );
  const { ask, listed } = await asker(hub);
  await waitFor(async () => (await listed()).wakeable);
  expect(await ask({ type: "computers.wake", id })).toMatchObject({ ok: true });
  const limited = sent.filter((entry) => entry.address === "255.255.255.255");
  expect(limited.map((entry) => entry.port).sort()).toEqual([7, 9]);
  expect(limited[0]?.packet.toString("hex")).toBe(`${"ff".repeat(6)}${"aabbccddeeff".repeat(16)}`);
}, 30_000);

test("a folder list is written when it changed, a waiting one when the connection goes", async () => {
  const id = "pc_0000000000000000";
  const profile = await tempDirectory("flecten-kept-");
  const store = new ComputerStore(profile, () => undefined);
  const saved = {
    id,
    name: "studio",
    named: true,
    route: { kind: "link" as const, url: "http://127.0.0.1:1" },
    deviceId: "dev_1",
    version: null,
    platform: null,
    lastSeenAt: null,
  };
  await store.save(saved, "dev_1.key");
  const file = join(profile, "computers", `${id}.json`);
  const folder = (name: string) => [
    { path: `/${name}`, projectRoot: null, name, trust: "trusted" as const, sessions: [] },
  ];
  const written = async () => (await readFile(file, "utf8").catch(() => "")).includes('"two"');
  store.keepProjects(id, folder("one"));
  store.keepProjects(id, folder("two"));
  expect(await written()).toBe(false);
  store.flushProjects(id);
  await waitFor(written);

  // Unchanged since what was read, and an unchanged record: nothing is written again.
  await store.stop();
  const again = new ComputerStore(profile, () => undefined);
  again.entries();
  const list = join(profile, "computers", "computers.json");
  const before = [(await stat(file)).mtimeMs, (await stat(list)).mtimeMs];
  await Bun.sleep(20);
  again.keepProjects(id, folder("two"));
  await again.save(saved);
  await again.stop();
  expect([(await stat(file)).mtimeMs, (await stat(list)).mtimeMs]).toEqual(before);
});

test("an unreadable list of led chats is kept aside, and a failed write is told", async () => {
  const profile = await tempDirectory("flecten-led-");
  const dir = join(profile, "computers");
  await Bun.write(join(dir, "led.json"), "{broken", { createPath: true });
  const store = new LedStore(profile, () => undefined);
  const aside = (await readdir(dir)).find((name) => name.startsWith("led.json.invalid-")) ?? "";
  expect(await readFile(join(dir, aside), "utf8")).toBe("{broken");
  // A folder where the file goes: nothing can be written there.
  await mkdir(join(dir, "led.json"));
  await expect(store.save()).rejects.toThrow();
});
