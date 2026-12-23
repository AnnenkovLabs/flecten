import { afterEach, expect, test } from "bun:test";
import { mkdir, readFile, realpath } from "node:fs/promises";
import { connect, createServer, type Socket } from "node:net";
import { join } from "node:path";
import type { ComputerProjects, ComputersState } from "../../shared/computers";
import { selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema } from "../../shared/remote";
import { WorkspaceReplySchema } from "../../src/daemon/schema";
import {
  cleanupDaemons,
  openSocket,
  type TestDaemon,
  tempDirectory,
  testDaemon,
  waitFor,
} from "../helpers/daemon";

const proxies: { close(): void }[] = [];
afterEach(async () => {
  await cleanupDaemons();
  for (const proxy of proxies.splice(0)) proxy.close();
});

async function freePort() {
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port ?? 0;
  await probe.stop(true);
  return port;
}

/** A TCP forwarder that can lose the network: `down` cuts every socket and refuses new ones. */
async function tcpProxy(target: number) {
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
  const proxy = {
    url: `http://127.0.0.1:${address.port}`,
    down() {
      cut = true;
      for (const socket of sockets) socket.destroy();
    },
    up() {
      cut = false;
    },
    /** The network is gone, but nobody has noticed yet: bytes vanish. */
    freeze() {
      for (const socket of sockets) socket.unpipe().resume();
    },
    close() {
      proxy.down();
      server.close();
    },
  };
  proxies.push(proxy);
  return proxy;
}

/** A daemon with its remote listener on, one saved folder and a folder to talk to it through. */
async function computer(name: string) {
  const profile = await tempDirectory(`flecten-${name}-`);
  const project = await realpath(await tempDirectory(`flecten-${name}-project-`));
  const port = await freePort();
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  selectProject(profile, project);
  const env = {
    PATH: process.env.PATH,
    HOME: profile,
    FLECTEN_TELEMETRY: "0",
    FLECTEN_NO_REPO_MAP: "1",
  };
  const started = await testDaemon({ profile, port: 0, env });
  const code = async () => {
    const response = await fetch(`${started.daemon.record.url}/v1/remote/pairings`, {
      method: "POST",
      headers: { authorization: `Bearer ${started.daemon.record.token}` },
    });
    return RemotePairingSchema.parse(await response.json()).code;
  };
  return { ...started, project, port, code, url: `http://127.0.0.1:${port}` };
}

type Reply = Record<string, unknown> & { ok: boolean };

async function asker(hub: TestDaemon) {
  const folder = await tempDirectory("flecten-control-");
  const { id } = await hub.client.open(folder);
  const ask = async (command: Record<string, unknown>) =>
    (await hub.client.call("POST", `/v1/workspaces/${id}/commands`, command)) as Reply;
  const state = async () =>
    (await ask({ type: "computers.list" })) as unknown as ComputersState & Reply;
  const listed = async () =>
    (await ask({ type: "computers.projects" })).computers as ComputerProjects[];
  return { ask, state, listed };
}

/** A hub that has added a peer through a proxy, so the network between them can be cut. */
async function pair() {
  const peer = await computer("peer");
  const hub = await computer("hub");
  const proxy = await tcpProxy(peer.port);
  const control = await asker(hub);
  const added = await control.ask({
    type: "computers.pair",
    url: `${proxy.url}/pair#code=${await peer.code()}`,
    code: "",
  });
  expect(added).toMatchObject({ ok: true, computer: { status: "online" } });
  const id = (added.computer as { id: string }).id;
  return { peer, hub, proxy, id, ...control };
}

async function openRemote(hub: TestDaemon, cwd: string, location: string) {
  const reply = await hub.client.call("POST", "/v1/workspaces", { cwd, location });
  return WorkspaceReplySchema.parse(reply).workspace.id;
}

test("pairing by link lists the computer online with its saved folder", async () => {
  const { peer, state, listed } = await pair();
  const [added] = (await state()).computers;
  expect(added).toMatchObject({ status: "online", route: "link", secure: true, error: null });
  expect(added?.version).toBeTruthy();
  await waitFor(async () =>
    Boolean((await listed())[0]?.projects.some((project) => project.path === peer.project)),
  );
}, 30_000);

test("a folder of another computer runs there and its events arrive once, also across a lost network", async () => {
  const { peer, hub, proxy, id, state } = await pair();
  const workspace = await openRemote(hub, peer.project, id);
  const socket = await openSocket(hub.daemon.record, workspace);
  const texts = () =>
    socket.frames
      .filter((frame) => frame.message.type === "message.delta")
      .map((frame) => frame.message.text);
  const answers = (requestId: string) =>
    socket.frames.filter((frame) => frame.message.requestId === requestId);

  socket.send({ type: "status", requestId: "one", fake: "emit", text: "a", count: 3 });
  await socket.next((frame) => frame.message.requestId === "one");
  expect(socket.frames.find((frame) => frame.message.type === "status")?.message.location).toBe(id);
  socket.send({ type: "sessions.list", requestId: "echo" });
  const echo = await socket.next((frame) => frame.message.requestId === "echo");
  expect(echo.message).toMatchObject({ ok: true, echo: "sessions.list" });

  // The same folder of the peer, spoken to directly while the hub cannot reach it.
  const there = (await peer.client.workspaces()).find((entry) => entry.cwd === peer.project);
  if (!there) throw new Error("the peer did not open the folder");
  proxy.down();
  await waitFor(async () => (await state()).computers[0]?.status !== "online");
  await peer.client.send(there.id, { type: "status", fake: "emit", text: "b", count: 3 });
  socket.send({ type: "status", requestId: "queued", fake: "emit", text: "c", count: 2 });
  proxy.up();
  await socket.next((frame) => frame.message.requestId === "queued", 15_000);
  await peer.client.send(there.id, { type: "status", fake: "emit", text: "d", count: 1 });
  await waitFor(() => texts().includes("d-0"));

  expect(texts()).toEqual(["a-0", "a-1", "a-2", "b-0", "b-1", "b-2", "c-0", "c-1", "d-0"]);
  expect(answers("queued")).toHaveLength(1);
  expect(socket.frames.filter((frame) => frame.message.type === "agent.exit")).toEqual([]);
}, 30_000);

test("a command cut off by a lost network runs exactly once", async () => {
  const { peer, hub, proxy, id, state } = await pair();
  const workspace = await openRemote(hub, peer.project, id);
  const socket = await openSocket(hub.daemon.record, workspace);
  socket.send({ type: "status", requestId: "ready" });
  await socket.next((frame) => frame.message.requestId === "ready");
  // One command is at work there when the network goes, the other never arrives.
  socket.send({ type: "status", requestId: "slow", delayMs: 4_000 });
  await Bun.sleep(200);
  proxy.freeze();
  socket.send({ type: "status", requestId: "lost", fake: "emit", text: "once", count: 1 });
  await Bun.sleep(200);
  proxy.down();
  await waitFor(async () => (await state()).computers[0]?.status !== "online");
  proxy.up();
  for (const requestId of ["slow", "lost"]) {
    const answer = await socket.next((frame) => frame.message.requestId === requestId, 15_000);
    expect(answer.message.ok).toBe(true);
  }
  expect(socket.frames.filter((frame) => frame.message.text === "once-0")).toHaveLength(1);
}, 30_000);

test("the same path here and there is two workspaces", async () => {
  const { peer, hub, id } = await pair();
  const local = await hub.client.open(peer.project);
  const remote = await openRemote(hub, peer.project, id);
  expect(remote).not.toBe(local.id);
  const here = await openSocket(hub.daemon.record, local.id);
  const there = await openSocket(hub.daemon.record, remote);
  here.send({ type: "status", requestId: "here", fake: "emit", text: "here", count: 1 });
  there.send({ type: "status", requestId: "there", fake: "emit", text: "there", count: 1 });
  await here.next((frame) => frame.message.requestId === "here");
  await there.next((frame) => frame.message.requestId === "there");
  const texts = (socket: typeof here) =>
    socket.frames.flatMap((frame) =>
      frame.message.type === "message.delta" ? [frame.message.text] : [],
    );
  expect(texts(here)).toEqual(["here-0"]);
  expect(texts(there)).toEqual(["there-0"]);
}, 30_000);

test("what runs and waits there is shown here, and leaves", async () => {
  const { peer, id, ask, listed } = await pair();
  const there = await peer.client.open(peer.project);
  const emit = (events: Record<string, unknown>[]) =>
    peer.client.send(there.id, { type: "status", fake: "events", events });
  const activity = async () => (await listed())[0]?.activity ?? [];
  await emit([
    { type: "session.started", sessionId: "s_1" },
    { type: "approval.requested", sessionId: "s_1", approval: { id: "a_1" } },
  ]);
  await waitFor(async () => (await activity())[0]?.approvals === 1);
  // Folders a window already holds are not sent again, what runs there is.
  const [held] = await listed();
  const known = { [id]: held?.revision };
  const [light] = (await ask({ type: "computers.projects", known })).computers as object[];
  expect(light).not.toHaveProperty("projects");
  expect(light).toHaveProperty("activity");
  expect(await activity()).toEqual([
    { cwd: peer.project, sessionId: "s_1", running: true, approvals: 1, questions: 0 },
  ]);
  await emit([
    { type: "approval.resolved", sessionId: "s_1", id: "a_1" },
    { type: "session.finished", sessionId: "s_1", result: { stopReason: "end" } },
  ]);
  await waitFor(async () => (await activity()).length === 0);
}, 30_000);

test("projects.list in a folder of another computer answers this computer's folders", async () => {
  const { peer, hub, id } = await pair();
  const workspace = await openRemote(hub, peer.project, id);
  const reply = (await hub.client.call("POST", `/v1/workspaces/${workspace}/commands`, {
    type: "projects.list",
  })) as { projects: { path: string }[] };
  const paths = reply.projects.map((project) => project.path);
  expect(paths).toContain(hub.project);
  expect(paths).not.toContain(peer.project);
}, 30_000);

test("itself, a second time, a phone and a removed hub are refused", async () => {
  const { peer, hub, ask, state } = await pair();
  const link = async (url: string, code: Promise<string>) =>
    ask({ type: "computers.pair", url, code: await code });
  expect(await link(hub.url, hub.code())).toMatchObject({ ok: false, code: "self" });
  expect(await link(peer.url, peer.code())).toMatchObject({ ok: false, code: "known" });
  expect((await state()).computers).toHaveLength(1);

  const phone = await fetch(`${peer.url}/api/pair`, {
    method: "POST",
    headers: { "content-type": "application/json", origin: peer.url },
    body: JSON.stringify({ code: await peer.code() }),
  });
  const cookie = phone.headers.get("set-cookie")?.split(";")[0] ?? "";
  expect((await fetch(`${peer.url}/api/computer`, { headers: { cookie } })).status).toBe(401);

  const admin = `${peer.daemon.record.url}/v1/remote`;
  const headers = { authorization: `Bearer ${peer.daemon.record.token}` };
  const remote = (await (await fetch(admin, { headers })).json()) as {
    devices: { id: string; kind: string }[];
  };
  const devices = remote.devices.filter((device) => device.kind === "computer");
  // The attempts that were refused left no device behind.
  expect(devices).toHaveLength(1);
  await fetch(`${admin}/devices/${devices[0]?.id}`, { method: "DELETE", headers });
  await waitFor(async () => (await state()).computers[0]?.status === "refused");
}, 30_000);

test("an upload for a folder there lands there", async () => {
  const { peer, hub, id } = await pair();
  const workspace = await openRemote(hub, peer.project, id);
  const upload = (target: string) =>
    fetch(`${hub.daemon.record.url}/v1/workspaces/${target}/uploads`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${hub.daemon.record.token}`,
        "content-type": "text/plain",
        "x-file-name": "note.txt",
      },
      body: "over there",
    });
  const response = await upload(workspace);
  expect(response.status).toBe(200);
  const { path } = (await response.json()) as { path: string };
  expect(path).toStartWith(peer.project);
  expect(await readFile(path, "utf8")).toBe("over there");
  // Sent again it is the same copy.
  expect(await (await upload(workspace)).json()).toEqual({ path });
  const local = await hub.client.open(hub.project);
  expect((await upload(local.id)).status).toBe(404);
}, 30_000);

test("folders there can be listed, saved and forgotten with the computer", async () => {
  const { peer, hub, id, ask, state } = await pair();
  await mkdir(join(peer.project, "child", ".git"), { recursive: true });
  await mkdir(join(peer.project, ".hidden"));
  expect(await ask({ type: "computers.folders", id, path: peer.project })).toMatchObject({
    ok: true,
    path: peer.project,
    folders: [{ name: "child", path: join(peer.project, "child"), repository: true }],
  });
  const child = join(peer.project, "child");
  expect(await ask({ type: "computers.projects.add", id, path: child })).toMatchObject({
    ok: true,
    project: { path: child, name: "child" },
  });
  await openRemote(hub, child, id);
  expect(await ask({ type: "computers.remove", id })).toMatchObject({ ok: true });
  expect((await state()).computers).toEqual([]);
  expect((await hub.client.workspaces()).some((entry) => entry.location === id)).toBe(false);
}, 30_000);
