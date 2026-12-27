import { afterEach, describe, expect, test } from "bun:test";
import { basename, join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { type DaemonRecord, readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { AGENT, agentEnv } from "../helpers/agent-process";
import {
  type HostClient,
  runningWorkspace,
  tempDirectory,
  waitFor,
  waitForState,
} from "../helpers/daemon-client";
import { cleanupHosts, startHost } from "../helpers/host";
import { processAlive } from "../helpers/process-alive";

type Message = Record<string, unknown>;
interface Bridge {
  start(): void;
  send(command: Message): void;
  park(): void;
  detach(): void;
  shutdown(): Promise<void>;
  active(): boolean;
}
interface Launch {
  command: string;
  args: string[];
  options: Record<string, unknown>;
}
type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

const { createAgentBridge } = require("../../shell/agent-bridge.mjs") as {
  createAgentBridge(options: {
    profile: string;
    launch(args: string[]): Launch;
    env(): Record<string, string | undefined>;
    workspace(): { cwd: string; projectless: boolean };
    message(message: Message): void;
    invalid(): void;
    lost(reason: string): void;
    log(line: string): void;
  }): Bridge;
};
const { daemonArguments, locateDaemon, spawnDaemon } = require("../../shell/daemon-client.mjs") as {
  daemonArguments(profile: string, workspace: { cwd: string; projectless: boolean }): string[];
  locateDaemon(profile: string, deps?: { fetch?: Fetch }): Promise<{ record: DaemonRecord } | null>;
  spawnDaemon(options: {
    profile: string;
    launch: Launch;
    env: Record<string, string | undefined>;
    log(line: string): void;
    readyTimeoutMs?: number;
  }): Promise<{ record: DaemonRecord }>;
};

const bridges: Bridge[] = [];

/** The last segment of a reported path: temporary folders differ in their symlinked prefix. */
function folder(path: unknown): string {
  return typeof path === "string" ? basename(path) : "";
}

afterEach(async () => {
  for (const bridge of bridges.splice(0)) await bridge.shutdown();
  await cleanupHosts();
});

const agentLaunch = (args: string[]): Launch => ({ command: AGENT, args, options: {} });

/** A daemon with scripted runtimes, which end when no window needs them. */
const scriptedHost = (profile?: string) =>
  startHost({
    args: ["--retain", "clients"],
    runtime: "fake-runtime",
    ...(profile && { profile }),
  });

/** A window has let go: the daemon ends such a runtime after a while. */
const released = (client: HostClient, id: string) =>
  waitFor(async () =>
    (await client.workspaces()).some((one) => one.id === id && one.clients === 0),
  );

function bridgeTo(
  profile: string,
  cwd: () => string,
  launch: (args: string[]) => Launch = () => {
    throw new Error("a running daemon must not be replaced");
  },
) {
  const messages: Message[] = [];
  const lost: string[] = [];
  const bridge = createAgentBridge({
    profile,
    launch,
    env: () => agentEnv(profile),
    workspace: () => ({ cwd: cwd(), projectless: false }),
    message: (message) => {
      messages.push(message);
    },
    invalid: () => undefined,
    lost: (reason) => {
      lost.push(reason);
    },
    log: () => undefined,
  });
  bridges.push(bridge);
  const reply = (requestId: string, timeoutMs?: number): Promise<Message> =>
    (async () => {
      let found: Message | undefined;
      await waitFor(() => {
        found = messages.find((message) => message.requestId === requestId);
        return found !== undefined;
      }, timeoutMs);
      return found ?? {};
    })();
  return { bridge, messages, lost, reply };
}

describe("shell bridge", () => {
  test("joins a running workspace live and lets go of it on detach", async () => {
    const { client, profile } = await scriptedHost();
    const cwd = await tempDirectory("flecten-bridge-live-");
    const { id } = await runningWorkspace(client, cwd);
    const { bridge, messages, lost, reply } = bridgeTo(profile, () => cwd);

    bridge.send({ type: "status", text: "queued before the connection", requestId: "first" });
    expect(await reply("first")).toMatchObject({ ok: true, text: "queued before the connection" });
    // The boot status of a runtime that already works is not replayed into a new window.
    expect(messages.map((message) => message.type)).toEqual(["response"]);
    expect(bridge.active()).toBe(true);

    bridge.detach();
    // The daemon gives a window that comes back ten seconds.
    await waitForState(client, id, "stopped", 20_000);
    expect([bridge.active(), lost]).toEqual([false, []]);
  }, 40_000);

  test("reads a starting runtime from its first line and follows the selected project", async () => {
    const { client, profile } = await scriptedHost();
    const first = await tempDirectory("flecten-bridge-first-");
    const second = await tempDirectory("flecten-bridge-second-");
    let selected = first;
    const { bridge, messages } = bridgeTo(profile, () => selected);

    bridge.start();
    bridge.start();
    await waitFor(() => messages.length > 0);
    expect(messages[0]?.type).toBe("status");
    expect(folder(messages[0]?.cwd)).toBe(basename(first));

    selected = second;
    bridge.detach();
    bridge.send({ type: "hello", requestId: "second" });
    await waitFor(() => messages.some((message) => message.requestId === "second"));
    const latest = messages.filter((message) => message.type === "status").at(-1);
    expect(folder(latest?.cwd)).toBe(basename(second));
    await waitFor(async () => {
      const clients = (await client.workspaces()).map((workspace) => workspace.clients);
      return clients.join() === "0,1";
    });
  });

  test("project navigation isolates background events, reuses a live workspace and releases idle ones", async () => {
    const { client, profile } = await scriptedHost();
    const first = await tempDirectory("flecten-bridge-first-");
    const second = await tempDirectory("flecten-bridge-second-");
    await Bun.write(join(first, "busy.flag"), "");
    let selected = first;
    const { bridge, messages, lost, reply } = bridgeTo(profile, () => selected);
    bridge.send({ type: "hello", requestId: "start" });
    await reply("start");
    const [initial] = await client.workspaces();
    if (!initial?.pid) throw new Error("Expected a live runtime");

    selected = second;
    bridge.park();
    bridge.send({ type: "hello", requestId: "next" });
    await reply("next");
    await waitFor(() => messages.some((event) => event.type === "projects.changed"));
    const [, current] = await client.workspaces();
    if (!current?.pid) throw new Error("Expected second runtime");
    // Broadcast into the original workspace while its chat is hidden.
    await client.send(initial.id, { type: "run", fake: "emit", text: "hidden" });
    expect((await client.workspaces())[0]).toMatchObject({ pid: initial.pid, clients: 1 });
    selected = first;
    bridge.park();
    bridge.send({ type: "hello", requestId: "back" });
    await reply("back");
    await released(client, current.id);
    expect((await client.workspaces())[0]).toMatchObject({ pid: initial.pid, clients: 1 });
    expect(messages.some((event) => event.type === "message.delta")).toBe(false);
    expect(
      messages.filter((event) => event.type === "response").map((event) => event.requestId),
    ).toEqual(["start", "next", "back"]);
    // A superseded connection must not consume the next project's hello.
    selected = second;
    bridge.park();
    bridge.send({ type: "hello", requestId: "superseded" });
    selected = first;
    bridge.park();
    bridge.send({ type: "hello", requestId: "quick-return" });
    await reply("quick-return");
    expect((await client.workspaces())[0]).toMatchObject({ pid: initial.pid, clients: 1 });
    expect(messages.some((event) => event.requestId === "superseded")).toBe(false);
    expect(lost).toEqual([]);
    bridge.park();
    await bridge.shutdown();
    await released(client, initial.id);
    expect(bridge.active()).toBe(false);
  });

  test("parked approvals and Worker questions send counts only, through timeout, stop and refocus", async () => {
    const { client, profile } = await scriptedHost();
    const first = await tempDirectory("flecten-waiting-");
    const second = await tempDirectory("flecten-foreground-");
    await Bun.write(join(first, "busy.flag"), "");
    let selected = first;
    const { bridge, messages, reply } = bridgeTo(profile, () => selected);
    bridge.send({ type: "hello", requestId: "start" });
    await reply("start");
    const [initial] = await client.workspaces();
    if (!initial) throw new Error("Expected a live runtime");
    selected = second;
    bridge.park();
    bridge.send({ type: "hello", requestId: "other" });
    await reply("other");
    messages.length = 0;

    const sessionId = "same";
    const approval = { id: "private-id", target: "private-file", arguments: ["private-arg"] };
    const question = { id: "private-id", questions: ["private-text"] };
    const worker = (event: Message) => ({
      type: "worker.event",
      event: { ...event, sessionId: "private-worker" },
    });
    const emit = (...events: Message[]) =>
      client.send(initial.id, {
        type: "run",
        fake: "events",
        events: events.map((event) => ({ sessionId, ...event })),
      });
    const expectPending = async (approvals: number, questions: number) => {
      const expected =
        approvals || questions ? [{ cwd: first, sessionId, approvals, questions }] : [];
      await waitFor(() =>
        isDeepStrictEqual(messages.findLast((message) => "pending" in message)?.pending, expected),
      );
    };

    await emit({ type: "approval.requested", approval });
    await expectPending(1, 0);
    const state = {
      epoch: "e",
      revision: 3,
      approvals: [approval],
      questions: [],
      queue: ["private"],
    };
    await emit(
      { type: "approval.requested", approval },
      { type: "session.state", state },
      worker({ type: "question.requested", question }),
    );
    await expectPending(1, 1);
    expect(messages.filter((message) => "pending" in message)).toHaveLength(2);
    await emit({ type: "approval.resolved", id: approval.id, by: "timeout" });
    await expectPending(0, 1);
    await emit(
      { type: "session.state", state: { ...state, approvals: [], revision: 4 } },
      { type: "session.state", state },
      worker({ type: "question.resolved", resolution: { id: question.id, status: "dismissed" } }),
    );
    await expectPending(0, 0);
    await emit({ type: "session.state", state: { ...state, revision: 5 } });
    await expectPending(1, 0);
    await emit({ type: "session.finished", result: { stopReason: "stopped" } });
    await expectPending(0, 0);
    const background = { ...question, background: true };
    const earlier = messages.filter((message) => "pending" in message).length;
    await emit(
      { type: "session.state", state: { ...state, revision: 5 } },
      { type: "question.requested", question: background },
      { type: "session.finished", result: { stopReason: "done" } },
      {
        type: "status",
        sessions: [
          { sessionId, state: { ...state, revision: 6, approvals: [], questions: [background] } },
        ],
      },
    );
    await expectPending(0, 1);
    expect(messages.filter((message) => "pending" in message)).toHaveLength(earlier + 1);
    expect(messages.every((event) => event.type === "projects.changed")).toBe(true);
    expect(JSON.stringify(messages)).not.toContain("private");

    selected = first;
    bridge.park();
    bridge.send({ type: "hello", requestId: "back" });
    await reply("back");
    await expectPending(0, 0);
    await emit({ type: "question.resolved", resolution: { id: question.id, status: "aborted" } });
    await waitFor(() => messages.some((event) => event.type === "question.resolved"));
  });

  test("reports a lost core and connects again on the next command", async () => {
    const first = await scriptedHost();
    const cwd = await tempDirectory("flecten-bridge-lost-");
    const { bridge, lost, reply } = bridgeTo(first.profile, () => cwd);
    bridge.send({ type: "status", requestId: "before" });
    await reply("before");

    await first.stop();
    await waitFor(() => lost.length === 1);
    expect(lost).toEqual(["the connection to the core was lost"]);

    await scriptedHost(first.profile);
    bridge.send({ type: "status", requestId: "after" });
    expect(await reply("after")).toMatchObject({ ok: true });
  });

  test("starts its own daemon with the real core and takes it down on shutdown", async () => {
    const profile = await tempDirectory("flecten-bridge-profile-");
    const cwd = await tempDirectory("flecten-bridge-own-");
    const { bridge, messages, lost, reply } = bridgeTo(profile, () => cwd, agentLaunch);

    bridge.send({ type: "hello", requestId: "hello-1" });
    // `hello` streams its result as `status`; the correlated command is still acknowledged.
    expect(await reply("hello-1", 15_000)).toEqual({
      type: "response",
      requestId: "hello-1",
      ok: true,
    });
    const status = () => messages.find((message) => message.type === "status");
    await waitFor(() => status() !== undefined, 15_000);
    expect(folder(status()?.cwd)).toBe(basename(cwd));

    const record = readDaemonRecord(profile);
    expect(record).toMatchObject({ owned: true, protocolVersion: 1 });
    const pid = record?.pid ?? 0;
    expect(processAlive(pid)).toBe(true);

    await bridge.shutdown();
    await waitFor(() => !processAlive(pid));
    expect(readDaemonRecord(profile)).toBeNull();
    expect([bridge.active(), lost]).toEqual([false, []]);
  });
});

describe("shell daemon client", () => {
  test("builds the arguments of a daemon owned by the app", () => {
    expect(daemonArguments("/profile", { cwd: "/work/app", projectless: false })).toEqual([
      "host",
      "start",
      "--owned",
      "--profile",
      "/profile",
      "--open",
      "/work/app",
    ]);
    expect(daemonArguments("/profile", { cwd: "/profile/chat", projectless: true }).at(-1)).toBe(
      "--projectless",
    );
  });

  test("finds nothing without a record or without an answer, and refuses another protocol", async () => {
    const empty = await tempDirectory("flecten-bridge-empty-");
    expect(await locateDaemon(empty)).toBeNull();

    const { record, profile } = await startHost();
    expect((await locateDaemon(profile))?.record.pid).toBe(record.pid);

    const unreachable = async (): Promise<Response> => {
      throw new Error("connection refused");
    };
    expect(await locateDaemon(profile, { fetch: unreachable })).toBeNull();

    const newer = async (): Promise<Response> =>
      Response.json({ name: "flectend", version: "9.0.0", protocolVersion: 99 });
    await expect(locateDaemon(profile, { fetch: newer })).rejects.toMatchObject({
      code: "host_incompatible",
      older: false,
    });
  });

  test("reports why a daemon did not start", async () => {
    const profile = await tempDirectory("flecten-bridge-failed-");
    const script = join(profile, "fail.ts");
    await Bun.write(script, 'console.error("profile is not writable"); process.exit(2);');
    const failed = spawnDaemon({
      profile,
      launch: { command: process.execPath, args: [script], options: {} },
      env: process.env,
      log: () => undefined,
    });
    await expect(failed).rejects.toThrow("profile is not writable");

    const quiet = join(profile, "quiet.ts");
    await Bun.write(quiet, "await Bun.sleep(60_000);");
    const slow = spawnDaemon({
      profile,
      launch: { command: process.execPath, args: [quiet], options: {} },
      env: process.env,
      log: () => undefined,
      readyTimeoutMs: 200,
    });
    await expect(slow).rejects.toThrow("did not start in time");
  });
});
