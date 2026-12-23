import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { readFile, realpath } from "node:fs/promises";
import { join } from "node:path";
import type { ComputerProjects } from "../../shared/computers";
import { selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema, type RemotePushPayload } from "../../shared/remote";
import { Approvals } from "../../src/daemon/remote/approvals";
import { AwayChats, type Watched } from "../../src/daemon/remote/away";
import * as webPush from "../../src/daemon/remote/web-push";
import { WorkspaceReplySchema } from "../../src/daemon/schema";
import type { WorkspaceRegistry } from "../../src/daemon/workspaces";
import { recordSessionEvent } from "../../src/store/events/index";
import { sessionPaths } from "../../src/store/paths";
import { appendEvent } from "../helpers/append-event";
import { cleanupDaemons, tempDirectory, testDaemon, waitFor } from "../helpers/daemon";

afterEach(async () => {
  await cleanupDaemons();
  mock.restore();
});

const HeaderSocket = WebSocket as unknown as new (
  url: string,
  options: { headers: Record<string, string> },
) => WebSocket;

/** A daemon with its remote listener on and one saved folder. */
async function computer(name: string) {
  const profile = await tempDirectory(`flecten-${name}-`);
  const project = await realpath(await tempDirectory(`flecten-${name}-project-`));
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port;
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
  };
  const { daemon } = await testDaemon({ profile, port: 0, env });
  const url = `http://127.0.0.1:${port}`;
  const code = async () => {
    const response = await fetch(`${daemon.record.url}/v1/remote/pairings`, {
      method: "POST",
      headers: { authorization: `Bearer ${daemon.record.token}` },
    });
    return RemotePairingSchema.parse(await response.json()).code;
  };
  return { project, url, code };
}

/** A paired browser (or computer) of one daemon. */
async function client(origin: string, code: string, kind?: "computer") {
  const send = (method: string, path: string, body?: unknown, cookie = "") =>
    fetch(`${origin}/api${path}`, {
      method,
      headers: { "content-type": "application/json", origin, cookie },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
  const paired = await send("POST", "/pair", { code, ...(kind ? { kind } : {}) });
  const cookie = paired.headers.get("set-cookie")?.split(";")[0] ?? "";
  const call = (method: string, path: string, body?: unknown) => send(method, path, body, cookie);
  const socket = async (workspace: string) => {
    const ws = new HeaderSocket(
      `${origin.replace("http", "ws")}/api/workspaces/${workspace}/socket`,
      { headers: { origin, cookie, "sec-websocket-protocol": "flecten.v1" } },
    );
    const messages: Record<string, unknown>[] = [];
    ws.onmessage = (event) => messages.push(JSON.parse(String(event.data)).message);
    await waitFor(() => messages[0]?.type === "stream.hello");
    let sent = 0;
    return async (command: Record<string, unknown>) => {
      const requestId = `r${++sent}`;
      ws.send(JSON.stringify({ command: { ...command, requestId } }));
      await waitFor(() => messages.some((message) => message.requestId === requestId), 15_000);
      return messages.find((message) => message.requestId === requestId) as Record<string, unknown>;
    };
  };
  const open = async (body: Record<string, unknown>) => {
    const response = await call("POST", "/workspaces", body);
    return WorkspaceReplySchema.parse(await response.json()).workspace.id;
  };
  const upload = async (workspace: string, name: string, text: string) => {
    const response = await fetch(`${origin}/api/workspaces/${workspace}/uploads`, {
      method: "POST",
      headers: { "content-type": "text/plain", "x-file-name": name, origin, cookie },
      body: text,
    });
    return ((await response.json()) as { path: string }).path;
  };
  return { call, socket, open, upload };
}

/** A chat in the folder's journal and index, as a runtime that ran it would leave it. */
async function saved(cwd: string, sessionId: string, startedBy?: { chat: string; model: string }) {
  const event = {
    type: "session.started" as const,
    sessionId,
    provider: "test",
    model: "test",
    prompt: sessionId,
    ...(startedBy ? { startedBy } : {}),
  };
  await appendEvent(sessionPaths(cwd, sessionId).events, event);
  await recordSessionEvent(cwd, event);
}
const finished = (sessionId: string) => ({
  type: "session.finished",
  sessionId,
  result: { stopReason: "end" },
});

const approval = (id: string, extra: Record<string, unknown> = {}) => ({
  id,
  action: "shell",
  tool: "shell",
  target: "ls",
  reason: "asks",
  createdAt: Date.now(),
  expiresAt: Date.now() + 600_000,
  ...extra,
});
const events = (...list: Record<string, unknown>[]) => ({
  type: "status",
  fake: "events",
  events: list,
});
const started = (sessionId: string) => ({ type: "session.started", sessionId, prompt: "go" });
const asked = (sessionId: string, request: ReturnType<typeof approval>) => ({
  type: "approval.requested",
  sessionId,
  approval: request,
});

test("a browser works on an added computer through its own, is told once and answers", async () => {
  const pushes: RemotePushPayload[] = [];
  spyOn(webPush, "sendPush").mockImplementation(async (_subscription, payload) => {
    pushes.push(payload);
    return 201;
  });
  const peer = await computer("peer");
  const hub = await computer("hub");
  for (const id of ["s_done", "s_ask", "s_risk"]) await saved(peer.project, id);
  await saved(peer.project, "s_led", { chat: "s_done", model: "test/test" });
  const browser = await client(hub.url, await hub.code());
  const subscribed = await browser.call("PUT", "/push", {
    endpoint: `https://push.example/${crypto.randomUUID()}`,
    keys: { p256dh: crypto.randomUUID(), auth: crypto.randomUUID() },
  });
  expect(subscribed.status).toBe(200);
  const local = await browser.socket(await browser.open({ cwd: hub.project }));
  const added = await local({
    type: "computers.pair",
    url: `${peer.url}/pair#code=${await peer.code()}`,
    code: "",
  });
  expect(added).toMatchObject({ ok: true, computer: { status: "online" } });
  const location = (added.computer as { id: string }).id;
  const listed = async () =>
    ((await local({ type: "computers.projects" })).computers as ComputerProjects[])[0];
  await waitFor(async () =>
    Boolean((await listed())?.projects.some((project) => project.path === peer.project)),
  );

  // Only folders that computer lists, and never for another computer.
  const unknown = { cwd: hub.project, location };
  expect((await browser.call("POST", "/workspaces", unknown)).status).toBe(403);
  const other = await client(hub.url, await hub.code(), "computer");
  const chained = await other.call("POST", "/workspaces", { cwd: peer.project, location });
  expect(chained.status).toBe(403);
  const id = await browser.open({ cwd: peer.project, location });
  expect((await other.call("GET", `/workspaces/${id}/socket`)).status).toBe(403);

  const there = await browser.socket(id);
  const upload = await browser.upload(id, "note.txt", "over the hub");
  expect(upload.startsWith(peer.project)).toBe(true);
  expect(await readFile(upload, "utf8")).toBe("over the hub");

  const running = async (sessionId: string) => {
    await there(events(started(sessionId)));
    await waitFor(async () =>
      Boolean((await listed())?.activity.some((chat) => chat.sessionId === sessionId)),
    );
    await there(events(finished(sessionId)));
    await waitFor(async () =>
      Boolean((await listed())?.activity.every((chat) => chat.sessionId !== sessionId)),
    );
  };
  // A chat another chat runs finishes without a word, as it would here.
  await running("s_led");
  await running("s_done");
  await waitFor(() => pushes.length === 1, 10_000);
  expect(pushes[0]).toMatchObject({ kind: "done", chat: "s_done" });
  expect(pushes[0]?.url).toContain(`session=s_done&computer=${location}`);

  await there(events(asked("s_ask", approval("approval_1"))));
  await waitFor(() => pushes.length === 2, 10_000);
  expect(pushes[1]).toMatchObject({ kind: "approval", approval: "approval_1" });
  const answer = {
    computer: location,
    project: peer.project,
    sessionId: "s_ask",
    approvalId: "approval_1",
    allow: true,
  };
  const stranger = await other.call("POST", "/answer", answer);
  expect(stranger.status).toBe(403);
  expect((await browser.call("POST", "/answer", answer)).status).toBe(200);
  expect((await browser.call("POST", "/answer", answer)).status).toBe(409);

  // Risky ones only open the chat.
  const risky = approval("approval_2", { risks: [{ id: "rm", label: "Delete", detail: "gone" }] });
  await there(events(asked("s_risk", risky)));
  await waitFor(() => pushes.length === 3, 10_000);
  expect(pushes[2]?.approval).toBeUndefined();
  const refused = { ...answer, sessionId: "s_risk", approvalId: "approval_2" };
  expect((await browser.call("POST", "/answer", refused)).status).toBe(409);

  // A chat the folder list does not show yet waits for the next list.
  await running("s_late");
  await Bun.sleep(300);
  expect(pushes).toHaveLength(3);
  await saved(peer.project, "s_late");
  await there(events({ type: "session.titled", sessionId: "s_late", title: "Late" }));
  await waitFor(() => pushes.length === 4, 10_000);
  expect(pushes[3]).toMatchObject({ kind: "done", chat: "s_late" });

  // The same for a chat of the computer itself, closed elsewhere before the tap.
  await local(events(started("s_here"), asked("s_here", approval("approval_3"))));
  await waitFor(() => pushes.length === 5);
  expect(pushes[4]).toMatchObject({ kind: "approval", approval: "approval_3" });
  await local({ type: "approval.respond", id: "approval_3", decision: "deny" });
  const late = {
    project: hub.project,
    sessionId: "s_here",
    approvalId: "approval_3",
    allow: true,
  };
  expect((await browser.call("POST", "/answer", late)).status).toBe(409);
  await Bun.sleep(300);
  expect(pushes).toHaveLength(5);
}, 60_000);

test("after two minutes without the link only what still waits is told", async () => {
  let clock = 0;
  const pushes: RemotePushPayload[] = [];
  const away = new AwayChats(
    new Approvals(),
    (payload) => pushes.push(payload),
    () => clock,
  );
  const chat = (sessionId: string, running: boolean, questions = 0) => ({
    cwd: "/p",
    sessionId,
    running,
    approvals: 0,
    questions,
  });
  const sessions = [{ id: "short" }, { id: "long" }, { id: "asks" }];
  const connection = {
    saved: { id: "pc_0000000000000001", name: "Studio" },
    status: "online",
    activity: [chat("short", true)],
    projects: [{ path: "/p", projectRoot: "/p", name: "p", trust: "trusted", sessions }],
    peerEpoch: "one",
  } as unknown as Watched;
  const registry = {
    open: () => ({ request: async () => "{}" }),
  } as unknown as WorkspaceRegistry;
  const report = async (patch: Partial<Watched>) => {
    Object.assign(connection, patch);
    away.check([connection], registry);
    await Bun.sleep(0);
  };
  const outage = async (ms: number, activity: Watched["activity"]) => {
    await report({ status: "offline", activity: [] });
    clock += ms;
    await report({ status: "online", activity });
  };

  await report({});
  await outage(119_000, [chat("long", true)]);
  expect(pushes.map((push) => push.kind)).toEqual(["done"]);
  await outage(121_000, [chat("asks", false, 1)]);
  expect(pushes.map((push) => push.kind)).toEqual(["done", "question"]);
});
