import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { createHandlers } from "../../src/app/server-handlers";
import type { AppService } from "../../src/app/service";
import { SessionPool } from "../../src/app/session-pool";
import { createSession } from "../../src/core/session/session";
import type { Event, RunResult } from "../../src/core/types";
import type { ModelProvider, ModelRequest } from "../../src/providers/types";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import type { AgentCommand, AgentEvent } from "../../ui/src/lib/types";
import type * as Ui from "../fixtures/session-state-ui";
import { scriptedProvider } from "../helpers/fake-provider";
import { untimed } from "../helpers/message-time";
import "../helpers/svelte-runes";

const ui = (await import("../fixtures/session-state-ui")) as typeof Ui;
const originalWindow = globalThis.window;

afterEach(() => {
  globalThis.window = originalWindow;
  ui.toast.dispose();
});

const limits = {
  maxOutputBytes: 50000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10000,
  readLimitLines: 2000,
};

function installMockBridge(
  handlers: ReturnType<typeof createHandlers>,
  fail: ReadonlySet<string> = new Set(),
) {
  const listeners = new Set<(event: AgentEvent) => void>();
  globalThis.window = {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        send(command: AgentCommand) {
          if (!("requestId" in command)) throw new Error("expected request");
          const respond = (value: object) => {
            for (const listener of listeners)
              listener({ type: "response", requestId: command.requestId, ...value } as AgentEvent);
          };
          queueMicrotask(() => {
            if (fail.has(command.type)) {
              respond({ ok: false, error: "IPC failed" });
              return;
            }
            const handler = handlers[command.type as keyof typeof handlers];
            Promise.resolve(handler(command)).then(
              (reply) => respond({ ok: true, ...reply }),
              (error) => respond({ ok: false, error: String(error) }),
            );
          });
        },
      },
    },
  } as unknown as Window & typeof globalThis;
}

test("queue.send shows the message visually right away and delivers it at the next safe point without duplicates", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-queue-send-"));
  const toolStarted = Promise.withResolvers<void>();
  const toolRelease = Promise.withResolvers<void>();
  const thirdTurnDone = Promise.withResolvers<void>();
  const requests: ModelRequest[] = [];
  let aborted = false;

  const tool = defineTool({
    name: "work",
    description: "test",
    schema: z.object({}),
    async execute(_args, context) {
      context.signal.addEventListener("abort", () => {
        aborted = true;
      });
      toolStarted.resolve();
      await toolRelease.promise;
      return { ok: true, output: "step complete" };
    },
  });

  const provider: ModelProvider = {
    id: "scripted",
    model: "scripted",
    async *stream(request) {
      requests.push(structuredClone(request));
      if (requests.length === 1) {
        yield { type: "tool_call", id: "c1", name: "work", args: {} };
        yield { type: "done", reason: "tool_use" };
      } else if (requests.length === 2) {
        yield { type: "text", delta: "handled urgent" };
        yield { type: "done", reason: "end" };
      } else {
        yield { type: "text", delta: "handled queued" };
        yield { type: "done", reason: "end" };
      }
    },
  };

  const pool = new SessionPool({
    maxActive: () => 4,
    create: async (sessionId) =>
      createSession({
        cwd,
        provider,
        providerId: "scripted",
        model: "scripted",
        system: "test",
        limits,
        tools: new ToolRegistry([tool], { limits }),
        maxOutputTokens: 1000,
        responseFormat: "conversation",
        context: { window: 100000, reserve: 1000 },
        loop: { maxTurns: 4, continuations: 0, parallelTools: false },
        logDir: () => join(cwd, "logs"),
        ...(sessionId ? { sessionId } : {}),
      }),
  });
  const handlers = createHandlers(
    { session: pool, info: () => ({}) } as AppService,
    () => undefined,
  );
  const fail = new Set<string>();
  installMockBridge(handlers, fail);

  const view = new ui.TaskView({ checkpointSaved() {} });
  const commands = new ui.TaskCommands(view, () => "s-send");
  const history = new ui.MessageHistory({
    view,
    sessionId: () => "s-send",
    connected: () => true,
    modelReady: () => Promise.resolve(),
    reasoning: () => "auto",
    difficulty: () => "standard",
    reload: () => Promise.resolve(),
  });
  const unsubscribe = pool.subscribeStamped((event) => {
    view.apply(event as Parameters<Ui.TaskView["apply"]>[0]);
    if (event.type === "session.finished" && requests.length === 3) thirdTurnDone.resolve();
  });

  try {
    const running = pool.send({ type: "run", sessionId: "s-send", prompt: "initial" });
    await toolStarted.promise;
    await handlers["queue.add"]({
      type: "queue.add",
      sessionId: "s-send",
      id: "q1",
      text: "stay queued",
    });
    await handlers["queue.add"]({
      type: "queue.add",
      sessionId: "s-send",
      id: "q2",
      text: "send right now",
    });

    fail.add("queue.send");
    await commands.sendQueued("q2");
    expect(view.queued.map((item) => item.id)).toEqual(["q1", "q2"]);
    expect(view.dispatched).toHaveLength(0);
    fail.clear();

    await commands.sendQueued("q2");

    // Visually sent immediately, while the current tool keeps running undisturbed.
    expect(aborted).toBe(false);
    expect(requests).toHaveLength(1);
    expect(view.queued.map((item) => item.id)).toEqual(["q1"]);
    expect(view.dispatched).toMatchObject([
      { kind: "message", queueId: "q2", pendingDelivery: true, text: "send right now" },
    ]);
    expect(
      history.items.filter((item) => item.kind === "message").map((item) => item.text),
    ).toEqual(["initial", "send right now"]);
    expect(history.blocked).toBe(true);

    toolRelease.resolve();
    await running;
    await thirdTurnDone.promise;

    expect(requests).toHaveLength(3);
    expect(untimed(requests[1]?.messages).at(-1)).toMatchObject({
      role: "user",
      content: "send right now",
    });
    expect(untimed(requests[2]?.messages).at(-1)).toMatchObject({
      role: "user",
      content: "stay queued",
    });
    expect(view.queued).toHaveLength(0);
    expect(view.dispatched).toHaveLength(0);
    expect(
      history.items.filter((item) => item.kind === "message").map((item) => item.text),
    ).toEqual(["initial", "send right now", "stay queued"]);
  } finally {
    toolRelease.resolve();
    unsubscribe();
    await pool.dispose();
    await rm(cwd, { recursive: true, force: true });
  }
});

test("queue.send runs the chosen queued message immediately when idle after a stop", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-queue-send-idle-"));
  const hold = Promise.withResolvers<void>();
  const thinking = Promise.withResolvers<void>();
  const finishedSecond = Promise.withResolvers<void>();
  const requests: ModelRequest[] = [];
  const provider: ModelProvider = {
    id: "test",
    model: "test",
    async *stream(request) {
      requests.push(structuredClone(request));
      if (requests.length === 1) {
        yield { type: "reasoning", delta: "working" };
        thinking.resolve();
        await hold.promise;
        yield { type: "done", reason: "end" };
      } else {
        yield { type: "text", delta: `reply ${requests.length}` };
        yield { type: "done", reason: "end" };
      }
    },
  };
  const session = createSession({
    cwd,
    sessionId: "s-idle",
    provider,
    providerId: "test",
    model: "test",
    tools: new ToolRegistry([], { limits }),
    system: "test",
    limits,
    maxOutputTokens: 1000,
    responseFormat: "conversation",
    context: { window: 100000, reserve: 1000 },
    loop: { maxTurns: 2, continuations: 0, parallelTools: false },
    logDir: () => join(cwd, "logs"),
  });
  const off = session.subscribe((event: Event) => {
    if (event.type === "session.finished" && requests.length === 3) finishedSecond.resolve();
  });
  try {
    const first = session.send({ type: "run", sessionId: "s-idle", prompt: "first" });
    await thinking.promise;
    await session.send({ type: "queue.add", id: "q1", text: "first queued" });
    await session.send({ type: "queue.add", id: "q2", text: "chosen queued" });
    await session.send({ type: "stop", mode: "graceful" });
    hold.resolve();
    expect((await first) as RunResult).toMatchObject({ stopReason: "stopped" });
    expect(session.peek().state?.queue.map((item) => item.id)).toEqual(["q1", "q2"]);

    await session.send({ type: "queue.send", id: "q2" });
    await finishedSecond.promise;

    expect(requests.map((req) => untimed(req.messages).at(-1)?.content)).toEqual([
      "first",
      "chosen queued",
      "first queued",
    ]);
    expect(session.peek().state?.queue).toEqual([]);
  } finally {
    hold.resolve();
    off();
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  }
});

test("stopping a run before delivery returns a force-sent message back to the queue tray", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-queue-send-stop-"));
  const started = Promise.withResolvers<void>();
  const provider: ModelProvider = {
    id: "test",
    model: "test",
    async *stream(_request, signal) {
      yield { type: "reasoning", delta: "working" };
      started.resolve();
      await new Promise<void>((_resolve, reject) => {
        const abort = () => reject(new Error("aborted"));
        signal.addEventListener("abort", abort, { once: true });
        if (signal.aborted) abort();
      });
    },
  };
  const session = createSession({
    cwd,
    sessionId: "s-stop",
    provider,
    providerId: "test",
    model: "test",
    tools: new ToolRegistry([], { limits }),
    system: "test",
    limits,
    maxOutputTokens: 1000,
    responseFormat: "conversation",
    context: { window: 100000, reserve: 1000 },
    loop: { maxTurns: 2, continuations: 0, parallelTools: false },
    logDir: () => join(cwd, "logs"),
  });
  const view = new ui.TaskView({ checkpointSaved() {} });
  const off = session.subscribe((event) => {
    view.apply(event as Parameters<Ui.TaskView["apply"]>[0]);
  });
  try {
    const running = session.send({ type: "run", sessionId: "s-stop", prompt: "start" });
    await started.promise;
    await session.send({ type: "queue.add", id: "q1", text: "wait for me" });
    await session.send({ type: "queue.send", id: "q1" });
    expect(view.queued).toHaveLength(0);
    expect(view.dispatched).toHaveLength(1);

    await session.send({ type: "stop", mode: "force" });
    await running;

    expect(view.dispatched).toHaveLength(0);
    expect(view.queued.map((item) => item.text)).toEqual(["wait for me"]);
  } finally {
    off();
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  }
});

test("queue.send works cleanly when scripted provider finishes normally on single turn", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-queue-send-single-"));
  const provider = scriptedProvider([
    [
      { type: "text", delta: "done" },
      { type: "done", reason: "end" },
    ],
  ]);
  const session = createSession({
    cwd,
    sessionId: "s-once",
    provider,
    providerId: "scripted",
    model: "scripted",
    tools: new ToolRegistry([], { limits }),
    system: "test",
    limits,
    maxOutputTokens: 1000,
    responseFormat: "conversation",
    context: { window: 100000, reserve: 1000 },
    loop: { maxTurns: 1, continuations: 0, parallelTools: false },
    logDir: () => join(cwd, "logs"),
  });
  const done = Promise.withResolvers<void>();
  const off = session.subscribe((event) => {
    if (event.type === "session.finished") done.resolve();
  });
  try {
    await session.send({ type: "queue.add", id: "q1", text: "start directly" });
    await session.send({ type: "queue.send", id: "q1" });
    await done.promise;
    expect(provider.requests).toHaveLength(1);
    expect(untimed(provider.requests[0]?.messages).at(-1)).toMatchObject({
      role: "user",
      content: "start directly",
    });
  } finally {
    off();
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  }
});
