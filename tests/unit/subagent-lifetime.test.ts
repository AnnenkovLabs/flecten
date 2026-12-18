import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { createConversation } from "../../src/app/conversation";
import { SessionLogs } from "../../src/app/session-logs";
import { workerTool } from "../../src/app/worker-tool";
import {
  createSession,
  type SessionHandle,
  type SessionOptions,
} from "../../src/core/session/session";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import { SubagentTasks } from "../../src/core/subagents/tasks";
import type { Event, RunResult } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { readSession } from "../../src/store/events/read";
import { ToolRegistry } from "../../src/tools/registry";
import { taskTool } from "../../src/tools/task/run";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { scriptedProvider } from "../helpers/fake-provider";

const fixtures: { cwd: string; session: SessionHandle; logs: SessionLogs }[] = [];
afterEach(async () => {
  for (const f of fixtures.splice(0)) {
    try {
      await f.session.dispose();
    } finally {
      await f.logs.closeAll();
      await rm(f.cwd, { recursive: true, force: true });
    }
  }
});

const limits = {
  maxOutputBytes: 50000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10000,
  readLimitLines: 2000,
};

function unwrapped(events: Event[]) {
  return events.flatMap((e) => (e.type === "worker.event" ? [e.event] : [e]));
}

async function waitForEvents(session: SessionHandle, predicate: () => boolean): Promise<void> {
  if (predicate()) return;
  await new Promise<void>((resolve) => {
    const off = session.subscribe(() => {
      if (predicate()) {
        off();
        resolve();
      }
    });
  });
}

async function createFixture(
  owner: "agent" | "conversation" | "worker",
  extraTalkerScripts: ModelEvent[][] = [],
  extraWorkerScripts: ModelEvent[][] = [],
) {
  const conversation = owner !== "agent";
  const cwd = await mkdtemp(join(tmpdir(), "subagent-lifetime-"));
  const gates = [Promise.withResolvers<void>(), Promise.withResolvers<void>()];
  const signals: AbortSignal[] = [];
  const ready = Promise.withResolvers<void>();
  const events: Event[] = [];
  const logs = new SessionLogs(cwd, () => []);
  const tools = new ToolRegistry([taskTool], { limits });
  const runtime = createSubagentRuntime({
    specs: [
      {
        id: "scout",
        name: "Scout",
        description: "test",
        systemPrompt: "test",
        allowedTools: [],
        permissions: [],
        budget: { maxTurns: 3, maxTokens: 1000 },
        resultSchema: z.object({ summary: z.string() }),
      },
    ],
    runChild: async (request) => {
      const index = signals.length;
      signals.push(request.signal);
      request.onEvent?.({
        type: "reasoning.delta",
        sessionId: `child${index}`,
        text: "Inspecting",
      });
      if (signals.length === 2) ready.resolve();
      await Promise.race([
        gates[index]?.promise,
        new Promise<void>((resolve) =>
          request.signal.addEventListener("abort", () => resolve(), { once: true }),
        ),
      ]);
      return {
        text: JSON.stringify({ summary: `Finished ${index}` }),
        usage: { input: 2, output: 3, cached: 0 },
      };
    },
  });
  const scripts: ModelEvent[][] = [
    [
      ...[0, 1].map((i) => ({
        type: "tool_call" as const,
        id: `task${i}`,
        name: "task",
        args: { agent: "scout", prompt: `Work ${i}` },
      })),
      { type: "done", reason: "tool_use" },
    ],
    [
      { type: "text", delta: "Stopped waiting" },
      { type: "done", reason: "end" },
    ],
    ...extraWorkerScripts,
  ];
  const provider = scriptedProvider(scripts);
  const options: SessionOptions = {
    cwd,
    sessionId: "parent",
    provider,
    providerId: "test",
    model: "test",
    tools,
    system: "test",
    limits,
    maxOutputTokens: 1000,
    context: { window: 100000, reserve: 1000 },
    loop: { maxTurns: 4, continuations: 0, parallelTools: true },
    logDir: (id) => join(cwd, id, "logs"),
    subagentRunnerFactory: runtime.factory,
    onEvent: (event) => logs.persist(event),
  };
  const talker = scriptedProvider([
    [
      {
        type: "tool_call",
        id: "worker",
        name: "worker",
        args: { operation: "start", task: "Work" },
      },
      { type: "done", reason: "tool_use" },
    ],
    [
      { type: "text", delta: "Working" },
      { type: "done", reason: "end" },
    ],
    ...extraTalkerScripts,
  ]);
  const session = conversation
    ? await createConversation(options, {
        events: [],
        configure: async (o, execute) => ({
          talker: {
            ...o,
            provider: talker,
            tools: new ToolRegistry([workerTool(execute)], { limits }),
            responseFormat: "conversation",
          },
          worker: { ...o, responseFormat: "structured" },
        }),
      })
    : createSession(options);
  fixtures.push({ cwd, session, logs });
  session.subscribe((event) => events.push(event));
  return { cwd, gates, signals, ready, events, scripts, session, conversation };
}

test("a user message in a Worker dialogue is routed to its two participants once", async () => {
  const f = await createFixture("conversation");
  const run = f.session.send({ type: "run", prompt: "Delegate twice" });
  await f.ready.promise;
  const ids = unwrapped(f.events).flatMap((e) =>
    e.type === "subagent.started" ? [e.subagent.id] : [],
  );
  const [first, second] = ids;
  if (!first || !second) throw new Error("Missing participants");
  const receipt = await f.session.send({
    type: "subagent.message",
    message: { target: { kind: "direct", ids: [first, second] }, text: "Coordinate" },
  });
  const posts = unwrapped(f.events).flatMap((e) =>
    e.type === "subagent.event" &&
    e.event.type === "subagent.update" &&
    e.event.update.kind === "message"
      ? [{ owner: e.id, message: e.event.update.message }]
      : [],
  );
  expect(posts.map((p) => p.owner)).toEqual(ids);
  for (const post of posts) {
    expect(receipt).toMatchObject({ id: post.message.id, state: "queued" });
    expect(post.message.from.id).toBe("user");
  }
  await f.session.send({ type: "stop", mode: "force" });
  await run;
});

for (const owner of ["agent", "conversation", "worker"] as const) {
  test(`${owner} graceful stop leaves children alive and each can stop separately`, async () => {
    const f = await createFixture(owner);
    const run = f.session.send({ type: "run", prompt: "Delegate twice" });
    await f.ready.promise;
    await f.session.send({
      type: "stop",
      mode: "graceful",
      ...(owner === "worker" ? { target: "worker" } : {}),
    });
    if (!f.conversation) expect(((await run) as RunResult).stopReason).toBe("stopped");
    else await run;
    expect(f.signals.map((signal) => signal.aborted)).toEqual([false, false]);
    expect(f.session.peek().jobs).toBeGreaterThanOrEqual(2);
    if (!f.conversation) expect(f.session.isBusy()).toBe(false);
    const children = unwrapped(f.events).filter((e) => e.type === "subagent.started");
    expect(children.map((e) => e.subagent.name)).toEqual(["Milo", "Lumi"]);
    expect(new Set(children.map((e) => e.subagent.avatar)).size).toBe(2);
    const first = children[0]?.subagent.id;
    if (!first) throw new Error("No child");
    expect(await f.session.send({ type: "subagent.stop", id: first })).toEqual({ stopped: true });
    expect(f.signals.map((signal) => signal.aborted)).toEqual([true, false]);
    f.gates[1]?.resolve();
    await waitForEvents(f.session, () =>
      unwrapped(f.events).some((e) => e.type === "subagent.finished" && !e.cancelled),
    );
    const finished = unwrapped(f.events).filter((e) => e.type === "subagent.finished");
    expect(finished).toHaveLength(2);
    expect(finished.find((e) => !e.cancelled)?.result).toMatchObject({
      ok: true,
      data: { summary: "Finished 1" },
    });
    if (!f.conversation) {
      const second = children[1]?.subagent.id;
      if (!second) throw new Error("Missing second child");
      f.scripts.splice(
        1,
        1,
        [
          { type: "tool_call", id: "list", name: "task", args: { operation: "list" } },
          { type: "done", reason: "tool_use" },
        ],
        [
          { type: "tool_call", id: "wait", name: "task", args: { operation: "wait", id: second } },
          { type: "done", reason: "tool_use" },
        ],
        [
          { type: "text", delta: "<summary>Reports collected</summary>" },
          { type: "done", reason: "end" },
        ],
      );
      await f.session.send({
        type: "run",
        sessionId: "parent",
        prompt: "Collect existing reports",
      });
      const toolResults = f.session.getHistory().filter((message) => message.role === "tool");
      expect(toolResults.some((message) => message.content.includes('"name":"Lumi"'))).toBe(true);
      expect(
        toolResults.some((message) => message.content.includes('"summary":"Finished 1"')),
      ).toBe(true);
      expect(f.signals).toHaveLength(2);
    }
    await f.session.flush();
    const stored = unwrapped(await readSession(f.cwd, "parent"));
    expect(stored.filter((e) => e.type === "subagent.started")).toHaveLength(2);
    expect(stored.filter((e) => e.type === "subagent.finished")).toHaveLength(2);
  });

  test(`${owner} force stop cancels running children and clears busy state immediately`, async () => {
    const f = await createFixture(owner);
    const run = f.session.send({ type: "run", prompt: "Delegate twice" });
    await f.ready.promise;
    await f.session.send({
      type: "stop",
      mode: "force",
      ...(owner === "worker" ? { target: "worker" } : {}),
    });
    if (!f.conversation) expect(((await run) as RunResult).stopReason).toBe("stopped");
    else {
      await run;
      await waitForEvents(f.session, () =>
        f.events.some((e) => e.type === "worker.event" && e.event.type === "session.finished"),
      );
    }
    expect(f.signals.map((signal) => signal.aborted)).toEqual([true, true]);
    expect(f.session.peek().jobs).toBe(0);
    expect(f.session.isBusy()).toBe(false);
    await waitForEvents(
      f.session,
      () => unwrapped(f.events).filter((e) => e.type === "subagent.finished").length === 2,
    );
    const finished = unwrapped(f.events).filter((e) => e.type === "subagent.finished");
    expect(finished.every((e) => e.cancelled)).toBe(true);
    await f.session.flush();
    const stored = unwrapped(await readSession(f.cwd, "parent"));
    expect(stored.filter((e) => e.type === "subagent.started")).toHaveLength(2);
    expect(stored.filter((e) => e.type === "subagent.finished")).toHaveLength(2);
  });
}

test("conversation worker.stop cancels orphaned subagents and lets a new worker.start run without deadlock", async () => {
  const f = await createFixture(
    "conversation",
    [
      [
        { type: "tool_call", id: "stop_w", name: "worker", args: { operation: "stop" } },
        { type: "done", reason: "tool_use" },
      ],
      [
        {
          type: "tool_call",
          id: "start_w2",
          name: "worker",
          args: { operation: "start", task: "Fresh task after stop" },
        },
        { type: "done", reason: "tool_use" },
      ],
      [
        { type: "text", delta: "Restarted worker cleanly" },
        { type: "done", reason: "end" },
      ],
      [
        { type: "text", delta: "All done" },
        { type: "done", reason: "end" },
      ],
    ],
    [
      [
        { type: "text", delta: "Fresh worker completed" },
        { type: "done", reason: "end" },
      ],
    ],
  );
  await f.session.send({ type: "run", prompt: "Start initial work" });
  await f.ready.promise;
  // Wait for Worker's first turn to finish waiting only after stop; Talker now sends stop then start.
  await f.session.send({ type: "run", prompt: "Stop worker and restart with fresh task" });
  expect(f.signals.map((s) => s.aborted)).toEqual([true, true]);
  await waitForEvents(
    f.session,
    () =>
      f.events.filter((e) => e.type === "worker.event" && e.event.type === "session.finished")
        .length === 2,
  );
  const toolMessages = f.session.getHistory().filter((m) => m.role === "tool");
  expect(toolMessages.some((m) => m.content.includes("Worker is already running"))).toBe(false);
  expect(toolMessages.some((m) => m.content.includes('"state":"running"'))).toBe(true);
  await waitForEvents(f.session, () => !f.session.isBusy());
  expect(f.session.isBusy()).toBe(false);
});

test("graceful stop then new worker.start works while detached subagents run, and force stop cancels them when idle", async () => {
  const f = await createFixture("conversation", [
    [
      {
        type: "tool_call",
        id: "start_w2",
        name: "worker",
        args: { operation: "start", task: "New task while children run" },
      },
      { type: "done", reason: "tool_use" },
    ],
    [
      { type: "text", delta: "Started second worker" },
      { type: "done", reason: "end" },
    ],
  ]);
  await f.session.send({ type: "run", prompt: "Start initial work" });
  await f.ready.promise;
  await f.session.send({ type: "stop", mode: "graceful", target: "worker" });
  await waitForEvents(f.session, () =>
    f.events.some((e) => e.type === "worker.event" && e.event.type === "session.finished"),
  );
  expect(f.signals.map((s) => s.aborted)).toEqual([false, false]);

  // Worker's own loop is idle even with detached subagents alive: starting a new worker must not deadlock.
  await f.session.send({ type: "run", prompt: "Start another task" });
  await waitForEvents(
    f.session,
    () =>
      f.events.filter((e) => e.type === "worker.event" && e.event.type === "session.finished")
        .length === 2,
  );
  const toolMessages = f.session.getHistory().filter((m) => m.role === "tool");
  expect(toolMessages.some((m) => m.content.includes("Worker is already running"))).toBe(false);

  // Force stop while Worker loop is idle still cancels the detached subagents and clears isBusy.
  await f.session.send({ type: "stop", mode: "force" });
  expect(f.signals.map((s) => s.aborted)).toEqual([true, true]);
  expect(f.session.peek().jobs).toBe(0);
  expect(f.session.isBusy()).toBe(false);
});

test("SubagentTasks.stopAll aborts running tasks, clears running count immediately, and is idempotent", async () => {
  const events: Event[] = [];
  const tasks = new SubagentTasks((e) => events.push(e));
  const hold = Promise.withResolvers<void>();
  const runtime = createSubagentRuntime({
    specs: [
      {
        id: "scout",
        name: "Scout",
        description: "test",
        systemPrompt: "test",
        allowedTools: [],
        permissions: [],
        budget: { maxTurns: 1, maxTokens: 500 },
        resultSchema: z.object({ summary: z.string() }),
      },
    ],
    runChild: async (req) => {
      await Promise.race([
        hold.promise,
        new Promise<void>((resolve) =>
          req.signal.addEventListener("abort", () => resolve(), { once: true }),
        ),
      ]);
      return {
        text: JSON.stringify({ summary: "done" }),
        usage: { input: 1, output: 1, cached: 0 },
      };
    },
  });
  const invocation = runtime.factory({
    sessionId: "s1",
    cwd: "/tmp",
    signal: new AbortController().signal,
    logDir: "/tmp",
    limits,
    reads: new ReadTracker(),
  });
  const t1 = tasks.start({ agent: "scout", prompt: "a" }, invocation, "s1", "c1");
  const t2 = tasks.start({ agent: "scout", prompt: "b" }, invocation, "s1", "c2");
  expect(tasks.running).toBe(2);
  expect(tasks.stopAll()).toBe(2);
  expect(tasks.running).toBe(0);
  expect(tasks.list().map((item) => item.state)).toEqual(["stopped", "stopped"]);
  expect(tasks.stopAll()).toBe(0);
  await Promise.all([t1.promise, t2.promise]);
  expect(events.filter((e) => e.type === "subagent.finished" && e.cancelled)).toHaveLength(2);
});
