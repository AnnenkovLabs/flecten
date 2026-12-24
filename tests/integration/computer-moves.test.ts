import { afterEach, beforeEach, expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { mkdir, readdir, readFile, realpath, writeFile } from "node:fs/promises";
import { connect, createServer, type Socket } from "node:net";
import { join } from "node:path";
import type { Move } from "../../shared/moves";
import { readProjectIndex, selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema } from "../../shared/remote";
import { runtimeCommand } from "../../src/daemon/runtime-process";
import {
  cleanupDaemons,
  runningWorkspace,
  tempDirectory,
  testDaemon,
  waitFor,
} from "../helpers/daemon";

const RUNTIME = [process.execPath, join(import.meta.dir, "../helpers/move-runtime.ts")];
const proxies: { close(): void }[] = [];
const home = process.env.HOME;
/** `~/Flecten` of the daemons in this process. */
let people: string;

beforeEach(async () => {
  people = await realpath(await tempDirectory("flecten-home-"));
  process.env.HOME = people;
});
afterEach(async () => {
  await cleanupDaemons();
  for (const proxy of proxies.splice(0)) proxy.close();
  if (home === undefined) delete process.env.HOME;
  else process.env.HOME = home;
});

/** A TCP forwarder that can lose the network, also after a number of bytes towards the target. */
async function tcpProxy(target: number) {
  const sockets = new Set<Socket>();
  let cut = false;
  let left = Number.POSITIVE_INFINITY;
  const proxy = {
    url: "",
    sent: 0,
    get cut() {
      return cut;
    },
    down() {
      cut = true;
      for (const socket of sockets) socket.destroy();
    },
    up() {
      cut = false;
      left = Number.POSITIVE_INFINITY;
    },
    downAfter(bytes: number) {
      left = bytes;
    },
    close() {
      proxy.down();
      server.close();
    },
  };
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
    from.on("data", (chunk) => {
      proxy.sent += chunk.length;
      left -= chunk.length;
      if (left < 0 && !cut) proxy.down();
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("no proxy port");
  proxy.url = `http://127.0.0.1:${address.port}`;
  proxies.push(proxy);
  return proxy;
}

async function computer(name: string, runtime: readonly string[] = RUNTIME) {
  const profile = await tempDirectory(`flecten-${name}-`);
  const project = await realpath(await tempDirectory(`flecten-${name}-project-`));
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port ?? 0;
  await probe.stop(true);
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  selectProject(profile, project);
  const env = {
    PATH: process.env.PATH,
    HOME: profile,
    FLECTEN_TELEMETRY: "0",
    FLECTEN_NO_REPO_MAP: "1",
    FLECTEN_SANDBOX_HOME: join(profile, "sandboxes"),
  };
  const options = { profile, port: 0, env };
  const start = () => testDaemon({ ...options, runtime });
  const asked = (type: string) => {
    const log = join(profile, "asked.log");
    if (!existsSync(log)) return [];
    return readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as Record<string, unknown>)
      .filter((command) => command.type === `chat.move.${type}`);
  };
  return { ...(await start()), start, asked, project, port };
}
type Computer = Awaited<ReturnType<typeof computer>>;

/** A hub with control of its moves, having added each peer through a proxy of its own. */
async function hubWith(...peers: Computer[]) {
  return hubOf(await computer("hub"), peers);
}

async function hubOf(hub: Computer, peers: Computer[]) {
  const control = await tempDirectory("flecten-control-");
  let daemon = { client: hub.client, daemon: hub.daemon };
  let workspace = (await daemon.client.open(control)).id;
  const ask = async (command: Record<string, unknown>) =>
    (await daemon.client.call("POST", `/v1/workspaces/${workspace}/commands`, command)) as Record<
      string,
      unknown
    >;
  const added = [];
  for (const peer of peers) {
    const proxy = await tcpProxy(peer.port);
    const pairing = await fetch(`${peer.daemon.record.url}/v1/remote/pairings`, {
      method: "POST",
      headers: { authorization: `Bearer ${peer.daemon.record.token}` },
    });
    const { code } = RemotePairingSchema.parse(await pairing.json());
    const reply = await ask({ type: "computers.pair", url: `${proxy.url}/pair#code=${code}` });
    expect(reply).toMatchObject({ ok: true, computer: { status: "online" } });
    added.push({ proxy, id: (reply.computer as { id: string }).id });
  }
  const move = async (from: object, to: object) => {
    const reply = await ask({ type: "computers.move", from, sessionId: "s_1", to });
    expect(reply).toMatchObject({ ok: true, move: { state: "moving", phase: "packing" } });
    return (reply.move as Move).id;
  };
  const state = async (id: string) =>
    ((await ask({ type: "computers.moves" })).moves as Move[]).find((entry) => entry.id === id);
  const until = async (id: string, check: (move: Move) => boolean) => {
    let found: Move | undefined;
    await waitFor(async () => {
      found = await state(id);
      return found !== undefined && check(found);
    }, 20_000);
    return found as Move;
  };
  const done = (id: string) => until(id, (move) => move.state === "done");
  const restart = async () => {
    await daemon.daemon.stop();
    daemon = await hub.start();
    workspace = (await daemon.client.open(control)).id;
  };
  const size = (bytes: number) => writeFile(join(hub.profile, "package-size"), String(bytes));
  return { hub, added, ask, move, state, until, done, restart, size };
}

const packages = (at: Computer) =>
  readdir(join(at.profile, "moves"), { withFileTypes: true }).then(
    (entries) => entries.filter((entry) => entry.isDirectory()).length,
    () => 0,
  );

test("a chat moves into a new folder there and back into the folder it came from", async () => {
  const peer = await computer("peer");
  const { hub, added, ask, move, done } = await hubWith(peer);
  const there = added[0]?.id ?? "";
  const moved = await done(await move({ cwd: hub.project }, { location: there }));
  const folder = moved.to.cwd ?? "";
  expect(folder).toStartWith(join(people, "Flecten", "flecten-hub-project-"));
  expect(existsSync(join(folder, ".git"))).toBe(true);
  expect(readProjectIndex(peer.profile).projects).toContainEqual(
    expect.objectContaining({ path: folder, trust: "trusted" }),
  );
  expect(moved).toMatchObject({ phase: "finishing", error: null, landed: { cwd: folder } });
  expect(moved.bytes).toBe(moved.total);
  expect(hub.asked("settle")).toMatchObject([
    { outcome: "left", to: { location: there, cwd: folder } },
  ]);
  expect(await packages(hub)).toBe(0);
  expect(await packages(peer)).toBe(0);

  const back = await done(await move({ location: there, cwd: folder }, { cwd: hub.project }));
  expect(back.landed?.cwd).toBe(hub.project);
  expect(peer.asked("settle")).toMatchObject([{ outcome: "left", to: { location: null } }]);
  expect(
    await ask({ type: "computers.move", from: { cwd: hub.project }, sessionId: "s_1", to: {} }),
  ).toMatchObject({ ok: false, code: "failed" });
}, 60_000);

test("a network lost during sending resumes without starting over", async () => {
  const peer = await computer("peer");
  const { hub, added, move, until, done, size } = await hubWith(peer);
  const [{ id: there, proxy } = { id: "", proxy: undefined }] = added;
  const total = 30 * 1024 * 1024;
  await size(total);
  proxy?.downAfter(20 * 1024 * 1024);
  const id = await move({ cwd: hub.project }, { location: there, cwd: peer.project });
  await until(id, (move) => move.phase === "sending" && move.bytes >= 16 * 1024 * 1024);
  await waitFor(() => proxy?.cut === true);
  await Bun.sleep(500);
  const before = proxy?.sent ?? 0;
  proxy?.up();
  await done(id);
  // Two chunks were already there: what goes now is the rest, not the whole package again.
  expect((proxy?.sent ?? 0) - before).toBeLessThan(total - 12 * 1024 * 1024);
  expect(peer.asked("land")).toHaveLength(1);
}, 60_000);

test("a daemon restarted during sending finishes the move", async () => {
  const peer = await computer("peer");
  const { hub, added, move, until, done, restart, size } = await hubWith(peer);
  const [{ id: there, proxy } = { id: "", proxy: undefined }] = added;
  await size(20 * 1024 * 1024);
  proxy?.downAfter(12 * 1024 * 1024);
  const id = await move({ cwd: hub.project }, { location: there, cwd: peer.project });
  await until(id, (move) => move.phase === "sending" && move.bytes >= 8 * 1024 * 1024);
  await waitFor(() => proxy?.cut === true);
  await restart();
  proxy?.up();
  await done(id);
  expect(hub.asked("pack")).toHaveLength(1);
  expect(peer.asked("land")).toHaveLength(1);
}, 60_000);

test("the reply of land is lost: the other side is asked and there is one copy", async () => {
  const peer = await computer("peer");
  const { hub, added, move, until, done } = await hubWith(peer);
  const [{ id: there, proxy } = { id: "", proxy: undefined }] = added;
  await writeFile(join(peer.profile, "silent-land"), "");
  const id = await move({ cwd: hub.project }, { location: there, cwd: peer.project });
  await waitFor(() => peer.asked("land").length === 1, 20_000);
  proxy?.down();
  await until(id, (move) => move.state === "unknown");
  expect(hub.asked("settle")).toEqual([]);
  proxy?.up();
  await done(id);
  expect(peer.asked("land")).toHaveLength(1);
  expect(hub.asked("settle")).toMatchObject([{ outcome: "left" }]);
}, 60_000);

test("a chat taken back while the other computer is gone is marked there when it returns", async () => {
  const peer = await computer("peer");
  const { hub, added, ask, move, until, state } = await hubWith(peer);
  const [{ id: there, proxy } = { id: "", proxy: undefined }] = added;
  await writeFile(join(peer.profile, "silent-land"), "");
  const id = await move({ cwd: hub.project }, { location: there, cwd: peer.project });
  await waitFor(() => peer.asked("land").length === 1, 20_000);
  proxy?.down();
  await until(id, (move) => move.state === "unknown");
  expect(await ask({ type: "computers.move.cancel", id })).toMatchObject({ ok: true });
  await until(id, (move) => move.state === "failed" && move.error === "closed");
  expect(hub.asked("settle")).toMatchObject([{ outcome: "stayed" }]);
  proxy?.up();
  await waitFor(() => peer.asked("settle").length === 1, 30_000);
  expect(peer.asked("settle")).toMatchObject([
    { outcome: "left", to: { location: null, cwd: hub.project } },
  ]);
  await until(id, (move) => move.detail !== null);
  expect((await state(id))?.state).toBe("failed");
}, 60_000);

test("a chat taken back during sending stays, and the folder made for it goes", async () => {
  const peer = await computer("peer");
  const { hub, added, ask, move, until, size } = await hubWith(peer);
  const [{ id: there, proxy } = { id: "", proxy: undefined }] = added;
  await size(20 * 1024 * 1024);
  proxy?.downAfter(12 * 1024 * 1024);
  const id = await move({ cwd: hub.project }, { location: there });
  const sending = await until(id, (move) => move.phase === "sending" && move.bytes > 0);
  await waitFor(() => proxy?.cut === true);
  proxy?.up();
  expect(await ask({ type: "computers.move.cancel", id })).toMatchObject({ ok: true });
  await until(id, (move) => move.state === "failed" && move.error === "closed");
  expect(hub.asked("settle")).toMatchObject([{ outcome: "stayed" }]);
  expect(peer.asked("land")).toEqual([]);
  await waitFor(() => !existsSync(sending.to.cwd ?? ""), 20_000);
  expect(await packages(hub)).toBe(0);
}, 60_000);

test("a chat moves between two added computers through this one, which keeps no copy", async () => {
  const one = await computer("one");
  const two = await computer("two");
  const { hub, added, move, done } = await hubWith(one, two);
  await writeFile(join(one.profile, "package-size"), String(10 * 1024 * 1024));
  const [from = "", to = ""] = added.map((entry) => entry.id);
  await done(await move({ location: from, cwd: one.project }, { location: to, cwd: two.project }));
  expect(one.asked("settle")).toMatchObject([{ outcome: "left", to: { location: to } }]);
  expect(two.asked("land")).toHaveLength(1);
  expect(await packages(hub)).toBe(0);
  expect(await packages(two)).toBe(0);
}, 60_000);

test("real runtimes carry a chat with its uncommitted work there and back", async () => {
  const real = runtimeCommand();
  const peer = await computer("peer", real);
  const hub = await computer("hub", real);
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], {
      cwd,
      encoding: "utf8",
    });
  git(hub.project, "init", "-q", "-b", "main");
  await writeFile(join(hub.project, "app.txt"), "one\n");
  git(hub.project, "add", "app.txt");
  git(hub.project, "commit", "-qm", "one");
  await writeFile(join(hub.project, "app.txt"), "two\n");
  await writeFile(join(hub.project, "new.txt"), "new\n");
  // Both computers have been in use: a runtime accepted their data folders before anything listed
  // them, and before the chat is written.
  await runningWorkspace(hub.client, hub.project);
  await runningWorkspace(peer.client, peer.project);
  const session = join(hub.project, ".flecten", "sessions", "s_1");
  await mkdir(session, { recursive: true });
  const events = [
    { type: "session.started", sessionId: "s_1", prompt: "Fix the parser", model: "m" },
    {
      type: "session.finished",
      sessionId: "s_1",
      result: {
        sessionId: "s_1",
        pass: false,
        stopReason: "end",
        summary: "",
        turns: 1,
        usage: { input: 0, output: 0, cached: 0 },
      },
    },
  ];
  const lines = events.map((event, index) => {
    const envelope = { seq: index + 1, ts: new Date().toISOString(), schemaVersion: 1 };
    return JSON.stringify({ ...envelope, sessionId: "s_1", event });
  });
  await writeFile(join(session, "events.jsonl"), `${lines.join("\n")}\n`);

  const { added, move, done } = await hubOf(hub, [peer]);
  const there = added[0]?.id ?? "";
  const moved = await done(await move({ cwd: hub.project }, { location: there }));
  const folder = moved.landed?.folder ?? "";
  expect(await readFile(join(folder, "app.txt"), "utf8")).toBe("two\n");
  expect(await readFile(join(folder, "new.txt"), "utf8")).toBe("new\n");
  const chatAt = (root: string) =>
    readFile(join(root, ".flecten", "sessions", "s_1", "events.jsonl"), "utf8");
  expect(await chatAt(moved.to.cwd ?? "")).toContain("Fix the parser");
  const mark = async (root: string) =>
    JSON.parse(await readFile(join(root, ".flecten", "sessions", "s_1", "move.json"), "utf8"));
  expect(await mark(hub.project)).toMatchObject({ state: "left", peer: { location: there } });

  await writeFile(join(folder, "app.txt"), "three\n");
  const back = await done(await move({ location: there, cwd: moved.to.cwd }, { cwd: hub.project }));
  expect(back.landed).toMatchObject({ place: "returned", folder: hub.project });
  expect(await readFile(join(hub.project, "app.txt"), "utf8")).toBe("three\n");
  expect(await mark(hub.project)).toMatchObject({ state: "arrived" });
  expect(await mark(moved.to.cwd ?? "")).toMatchObject({ state: "left" });
}, 90_000);
