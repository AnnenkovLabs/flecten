import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { acquireOrAttach, connectToBroker } from "../../src/app/sidecar-attach";
import {
  BROKER_PROTOCOL_VERSION,
  type SidecarBroker,
  startSidecarBroker,
} from "../../src/app/sidecar-broker";
import { ProjectLockedError } from "../../src/errors";

const roots: string[] = [];
const brokers: SidecarBroker[] = [];
const children: Bun.Subprocess[] = [];

async function project(): Promise<string> {
  const root = await mkdtemp(join(tmpdir(), "flecten-broker-"));
  roots.push(root);
  return root;
}

afterEach(async () => {
  for (const broker of brokers.splice(0)) await broker.close();
  for (const child of children.splice(0)) {
    child.kill("SIGKILL");
    await child.exited;
  }
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

describe("sidecar broker", () => {
  test("authenticates clients, isolates direct replies, broadcasts events, and cleans up socket", async () => {
    const cwd = await project();
    const attached: string[] = [];
    const broker = await startSidecarBroker({
      cwd,
      onAttach(client) {
        attached.push(client.id);
        client.send({ type: "welcome", clientId: client.id });
      },
      onLine(line, client) {
        const parsed = JSON.parse(line) as { requestId?: string; echo?: string };
        client.send({ type: "response", requestId: parsed.requestId, echo: parsed.echo });
      },
    });
    brokers.push(broker);

    if (process.platform !== "win32") {
      expect((await stat(broker.endpoint.socket)).mode & 0o777).toBe(0o600);
    }

    const holder = {
      pid: process.pid,
      token: "t1",
      startedAt: new Date().toISOString(),
      ...broker.endpoint,
    };

    const a = await connectToBroker(holder);
    const b = await connectToBroker(holder);
    expect(a).not.toBeNull();
    expect(b).not.toBeNull();
    expect(broker.clientCount()).toBe(2);

    const aMessages: Record<string, unknown>[] = [];
    const bMessages: Record<string, unknown>[] = [];
    a?.onLine((line) => aMessages.push(JSON.parse(line) as Record<string, unknown>));
    b?.onLine((line) => bMessages.push(JSON.parse(line) as Record<string, unknown>));

    a?.sendLine(JSON.stringify({ requestId: "r1", echo: "from-a" }));
    b?.sendLine(JSON.stringify({ requestId: "r1", echo: "from-b" }));
    broker.broadcast({ type: "broadcast.event", value: 42 });

    await Bun.sleep(100);
    expect(aMessages.some((m) => m.type === "welcome")).toBe(true);
    expect(aMessages.some((m) => m.echo === "from-a")).toBe(true);
    expect(aMessages.some((m) => m.echo === "from-b")).toBe(false);
    expect(aMessages.some((m) => m.type === "broadcast.event" && m.value === 42)).toBe(true);

    expect(bMessages.some((m) => m.echo === "from-b")).toBe(true);
    expect(bMessages.some((m) => m.echo === "from-a")).toBe(false);
    expect(bMessages.some((m) => m.type === "broadcast.event" && m.value === 42)).toBe(true);

    a?.close();
    b?.close();
    await Promise.all([a?.closed, b?.closed]);
    await broker.close();
    brokers.pop();
    if (process.platform !== "win32") {
      expect(await Bun.file(broker.endpoint.socket).exists()).toBe(false);
    }
  });

  test("rejects wrong secret and mismatched protocolVersion", async () => {
    const cwd = await project();
    const broker = await startSidecarBroker({
      cwd,
      onAttach() {},
      onLine() {},
    });
    brokers.push(broker);

    const badSecret = await connectToBroker({
      pid: process.pid,
      token: "t1",
      startedAt: new Date().toISOString(),
      socket: broker.endpoint.socket,
      secret: "wrong-secret",
      protocolVersion: BROKER_PROTOCOL_VERSION,
    });
    expect(badSecret).toBeNull();

    const badVersion = await connectToBroker({
      pid: process.pid,
      token: "t1",
      startedAt: new Date().toISOString(),
      socket: broker.endpoint.socket,
      secret: broker.endpoint.secret,
      protocolVersion: BROKER_PROTOCOL_VERSION + 1,
    });
    expect(badVersion).toBeNull();
    expect(broker.clientCount()).toBe(0);
  });

  test("acquireOrAttach attaches to live broker or throws ProjectLockedError when unattachable", async () => {
    const cwd = await project();
    const other = Bun.spawn(["sleep", "30"], { stdout: "ignore", stderr: "ignore" });
    children.push(other);

    await mkdir(join(cwd, ".flecten"), { recursive: true });
    const lockPath = join(cwd, ".flecten", "sidecar.lock");
    await writeFile(
      lockPath,
      JSON.stringify({ pid: other.pid, token: "foreign", startedAt: new Date().toISOString() }),
    );

    const err = await acquireOrAttach(cwd, 200).catch((caught: unknown) => caught);
    expect(err).toBeInstanceOf(ProjectLockedError);

    const broker = await startSidecarBroker({ cwd, onAttach() {}, onLine() {} });
    brokers.push(broker);
    await writeFile(
      lockPath,
      JSON.stringify({
        pid: other.pid,
        token: "foreign",
        startedAt: new Date().toISOString(),
        ...broker.endpoint,
      }),
    );

    const acquired = await acquireOrAttach(cwd, 500);
    expect(acquired.mode).toBe("attached");
    if (acquired.mode === "attached") {
      expect(acquired.holderPid).toBe(other.pid);
      acquired.broker.close();
      await acquired.broker.closed;
    }
  });
});
