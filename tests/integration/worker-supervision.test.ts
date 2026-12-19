import { afterEach, expect, test } from "bun:test";
import { rm } from "node:fs/promises";
import { join } from "node:path";
import { createConversation } from "../../src/app/conversation";
import { conversationOptions } from "../../src/app/conversation-options";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { SessionHandle, SessionOptions } from "../../src/core/session/session";
import type { Event } from "../../src/core/types";
import { clearProviderRateLimits } from "../../src/providers/rate-limit";
import { createProvider } from "../../src/providers/registry";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { SandboxManager } from "../../src/sandbox/manager";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";
import { untimed } from "../helpers/message-time";
import { tempProject, tempRepo } from "../helpers/review";
import { bunFileCommand } from "../helpers/shell-command";
import { bunCommand, idleSource } from "../helpers/terminal-fixtures";

const sessions: SessionHandle[] = [];
const paths: string[] = [];
afterEach(async () => {
  await Promise.all(sessions.splice(0).map((session) => session.dispose()));
  await Promise.all(paths.splice(0).map((path) => rm(path, { recursive: true, force: true })));
});

const answer: ModelEvent[] = [
  { type: "text", delta: "<summary>Finished</summary>" },
  { type: "done", reason: "end" },
];
const progress: ModelEvent[] = [
  { type: "text", delta: "Checking." },
  { type: "done", reason: "end" },
];
const call = (name: string, args: unknown): ModelEvent => ({
  type: "tool_call",
  id: crypto.randomUUID(),
  name,
  args,
});
const tools = (...calls: ModelEvent[]): ModelEvent[] => [
  ...calls,
  { type: "done", reason: "tool_use" },
];
const control = (args: unknown) => tools(call("worker", args));

async function project() {
  const cwd = await tempProject({ "a.txt": "a", "b.txt": "b" });
  paths.push(cwd);
  return cwd;
}

async function until(ready: () => boolean) {
  const limit = Date.now() + 7000;
  while (!ready()) {
    if (Date.now() > limit) throw new Error("Timed out waiting for Worker");
    await Bun.sleep(10);
  }
}

function blockAfter(scripts: ModelEvent[][], onAbort = () => {}) {
  const worker = scriptedProvider(scripts);
  const stream = worker.stream;
  worker.stream = async function* (req, signal) {
    if (worker.requests.length === scripts.length) {
      worker.requests.push(req);
      await new Promise<void>((resolve) => {
        if (signal.aborted) resolve();
        else signal.addEventListener("abort", () => resolve(), { once: true });
      });
      onAbort();
      signal.throwIfAborted();
    }
    yield* stream(req, signal);
  };
  return worker;
}

async function chat(
  cwd: string,
  worker: ModelProvider,
  pace: Record<string, unknown> = {},
  sessionId = "s_watch",
) {
  const config = HarnessConfigSchema.parse({
    useDefaults: false,
    catalog: { autoRefresh: false },
    sandbox: { enabled: false },
  });
  const scripts = [control({ operation: "start", task: "Check files", ...pace }), progress];
  const talker = scriptedProvider(scripts);
  const opts: SessionOptions = {
    cwd,
    sessionId,
    provider: talker,
    providerId: "fake",
    model: "fake",
    system: "test",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100000, reserve: 5000 },
    loop: { ...config.loop, maxTurns: 12 },
    tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
    logDir: (id) => join(cwd, ".flecten", "sessions", id, "logs"),
  };
  const session = await createConversation(opts, {
    events: [],
    terminalSilenceMs: 250,
    async configure(current, execute) {
      const roles = await conversationOptions(current, config, [], execute);
      return {
        talker: { ...roles.talker, provider: talker },
        worker: {
          ...roles.worker,
          provider: worker,
          reasoning: "high",
          reasoningLevels: ["low", "medium", "high"],
        },
      };
    },
  });
  sessions.push(session);
  const events: Event[] = [];
  session.subscribe((e) => events.push(e));
  const send = (prompt: string) => session.send({ type: "run", prompt });
  const status = async () =>
    (
      (await session.send({ type: "status" })) as {
        worker: {
          watchdog: { incidentId: string; kind: string; cause?: string }[];
          checkpointId?: string;
          running: boolean;
          result?: { stopReason: string };
        };
      }
    ).worker;
  async function command(args: unknown) {
    await until(() => !session.peek().running);
    scripts[talker.requests.length] = control(args);
    scripts[talker.requests.length + 1] = progress;
    const index = events.length;
    await send("Inspect the current state.");
    const e = events.slice(index).find((e) => e.type === "tool.finished");
    if (e?.type !== "tool.finished") throw new Error("Missing control result");
    return e.result;
  }
  return { session, events, send, status, command, talker, scripts };
}

test("sprint changes only Worker effort and appends one clock per batch after tool data", async () => {
  const worker = scriptedProvider([
    tools(call("read", { path: "a.txt" }), call("read", { path: "b.txt" })),
    tools(call("read", { path: "missing.txt" })),
    answer,
  ]);
  const h = await chat(await project(), worker, { mode: "sprint" });
  h.scripts.push(answer);
  await h.send("Сделай быстро");
  await until(() => !h.session.isBusy());
  const [first, second, third] = worker.requests;
  expect(first?.reasoning).toBe("medium");
  expect(first?.messages[0]?.content).toContain("## Sprint");
  expect(second?.system).toEqual(first?.system);
  expect(third?.messages.slice(0, second?.messages.length)).toEqual(second?.messages);
  const results = third?.messages.filter((m) => m.role === "tool");
  expect(results?.length).toBe(3);
  expect(results?.[0]?.content).not.toContain("[time:");
  for (const result of results?.slice(1) ?? []) expect(result.content).toEndWith("mode=sprint]");
  expect(untimed(h.talker.requests[0]?.messages)[0]?.content).toBe("Сделай быстро");
  expect(h.talker.requests[0]?.system).not.toContain("[time:");
});

test("deadline aborts an in-flight model and never claims success", async () => {
  let cancelled = false;
  const h = await chat(
    await project(),
    blockAfter([], () => {
      cancelled = true;
    }),
    { seconds: 1 },
  );
  await h.send("One second");
  await until(() => !h.session.isBusy());
  expect(cancelled).toBe(true);
  expect((await h.status()).result).toMatchObject({ stopReason: "budget", pass: false });
});

test("a sprint passes its target and still delivers the result", async () => {
  const worker = scriptedProvider([tools(call("read", { path: "a.txt" })), answer]);
  const stream = worker.stream;
  worker.stream = async function* (req, signal) {
    if (worker.requests.length === 0) await Bun.sleep(1200);
    signal.throwIfAborted();
    yield* stream(req, signal);
  };
  const h = await chat(await project(), worker, { mode: "sprint", seconds: 1 });
  h.scripts.push(answer);
  await h.send("За секунду");
  await until(() => !h.session.isBusy());
  expect(worker.requests[1]?.messages.at(-1)?.content).toContain("left=0s, over=");
  expect((await h.status()).result?.stopReason).not.toBe("budget");
});

test("an actual silent interactive command wakes Talker, only a live incident can close it", async () => {
  const cwd = await project();
  const command = await bunCommand(cwd, idleSource);
  const worker = scriptedProvider([tools(call("bash", { interactive: true, command })), answer]);
  const h = await chat(cwd, worker);
  h.scripts.push(progress);
  await h.send("Run it");
  await until(() => h.talker.requests.length >= 3);
  const [incident] = (await h.status()).watchdog;
  expect(incident?.kind).toBe("silent_pty");
  expect(h.talker.requests[2]?.messages.at(-1)?.content).toContain("silent_pty");
  expect((await h.command({ operation: "kill", incidentId: crypto.randomUUID() })).ok).toBe(false);
  expect((await h.command({ operation: "kill", incidentId: incident?.incidentId })).ok).toBe(true);
  await until(() => !h.session.isBusy());
  expect((await h.status()).watchdog).toEqual([]);
  expect(
    h.events.some(
      (e) => e.type === "worker.event" && e.event.type === "tool.finished" && !e.event.result.ok,
    ),
  ).toBe(true);
  expect((await h.command({ operation: "kill", incidentId: incident?.incidentId })).ok).toBe(false);
}, 15000);

test("a third repeated read wakes Talker and a restart preserves the assignment and deadline", async () => {
  const worker = blockAfter(
    Array.from({ length: 3 }, () => tools(call("read", { path: "a.txt" }))),
  );
  const h = await chat(await project(), worker, { seconds: 20 });
  h.scripts.push(progress);
  await h.send("Read");
  await until(() => worker.requests.length === 4 && h.talker.requests.length >= 3);
  const [incident] = (await h.status()).watchdog;
  expect(incident).toMatchObject({ kind: "doom_loop", cause: "read_repeat" });
  expect(
    h.events.some((e) => e.type === "task.progress" && e.progress.attention?.kind === "looping"),
  ).toBe(true);
  const result = await h.command({
    operation: "restart",
    incidentId: incident?.incidentId,
    message: "Inspect b instead",
  });
  expect(result.ok).toBe(true);
  await until(() => worker.requests.length >= 5);
  expect(worker.requests[4]?.messages.at(-1)?.content).toContain("Inspect b instead");
  const limits = h.events.flatMap((e) =>
    e.type === "worker.event" && e.event.type === "session.started"
      ? [e.event.budget?.limits.wallClockMs ?? 0]
      : [],
  );
  expect(limits.length).toBe(2);
  expect(limits[1]).toBeLessThan(limits[0] ?? 0);
});

test("a provider 429 wakes Talker without bypassing retry-after", async () => {
  const worker = scriptedProvider([]);
  let attempts = 0;
  worker.stream = async function* () {
    attempts++;
    if (attempts === 1)
      throw Object.assign(new Error("Throttled"), { status: 429, retryAfterMs: 30000 });
    yield* answer;
  };
  const h = await chat(await project(), worker);
  h.scripts.push(progress);
  await h.send("Check");
  // A fast 429 can reach the current Talker turn at its safe boundary.
  await until(() =>
    h.talker.requests.some((r) =>
      r.messages.some((m) => m.content.includes("Worker watchdog: rate_limit")),
    ),
  );
  const [incident] = (await h.status()).watchdog;
  expect(incident).toMatchObject({ kind: "rate_limit", attempt: 1 });
  expect(
    (await h.command({ operation: "restart", incidentId: incident?.incidentId, message: "Retry" }))
      .ok,
  ).toBe(false);
  expect(attempts).toBe(1);
  await h.session.send({ type: "stop" });
  expect((await h.status()).watchdog).toEqual([]);
});

test("HTTP 429 wakes Talker before the transport finishes its internal wait", async () => {
  let attempts = 0;
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch() {
      attempts++;
      return Response.json(
        { error: { message: "Throttled", type: "rate_limit_error" } },
        { status: 429, headers: { "retry-after": "30" } },
      );
    },
  });
  try {
    const config = HarnessConfigSchema.parse({
      useDefaults: false,
      provider: "transport429",
      model: "mock",
      providers: {
        transport429: {
          protocol: "openai-chat",
          baseUrl: server.url.href,
          models: { mock: { context: 128000, output: 4096, tools: true, reasoning: false } },
        },
      },
    });
    const h = await chat(await project(), createProvider(config).provider);
    h.scripts.push(progress);
    await h.send("Check HTTP");
    await until(() =>
      h.talker.requests.some((r) =>
        r.messages.some((m) => m.content.includes("Worker watchdog: rate_limit")),
      ),
    );
    expect((await h.status()).watchdog[0]).toMatchObject({ kind: "rate_limit", attempt: 1 });
    expect(attempts).toBe(1);
    await h.session.send({ type: "stop" });
  } finally {
    server.stop(true);
    clearProviderRateLimits("transport429");
  }
});

test("three simultaneous sandboxes write independent ports and roll back only their own shell receipt", async () => {
  const cwd = await tempRepo({ "run.mjs": 'await Bun.write("port.txt",process.env.PORT);' });
  const home = await tempProject();
  paths.push(cwd, home);
  const manager = new SandboxManager({
    project: cwd,
    root: join(home, "trees"),
    ports: join(home, "ports"),
  });
  const group = await Promise.all(
    [1, 2, 3].map(async (index) => {
      const sessionId = `s_concurrent_${index}`;
      const box = await manager.create({ owner: { kind: "chat", label: "Parallel", sessionId } });
      const worker = blockAfter([tools(call("bash", { command: bunFileCommand("run.mjs") }))]);
      const h = await chat(cwd, worker, {}, sessionId);
      return { h, box, worker };
    }),
  );
  await Promise.all(group.map(({ h }) => h.send("Start")));
  await until(() => group.every(({ worker }) => worker.requests.length === 2));
  expect(new Set(group.map((item) => item.box.port)).size).toBe(3);
  for (const { h, worker, box } of group) {
    expect((await h.status()).running).toBe(true);
    expect(worker.requests[1]?.messages.at(-1)?.content).toContain("mode=standard]");
    expect(await Bun.file(join(box.path, "port.txt")).text()).toBe(String(box.port));
  }
  const [one, two, three] = group;
  if (!one || !two || !three) throw new Error("Missing chat");
  const id = (await one.h.status()).checkpointId;
  expect(id).toBeDefined();
  expect((await one.h.command({ operation: "rollback", checkpointId: id })).ok).toBe(false);
  await one.h.command({ operation: "stop" });
  expect(
    (
      await one.h.command({
        operation: "rollback",
        checkpointId: (await two.h.status()).checkpointId,
      })
    ).ok,
  ).toBe(false);
  expect((await one.h.command({ operation: "rollback", checkpointId: id })).ok).toBe(true);
  expect(await Bun.file(join(one.box.path, "port.txt")).exists()).toBe(false);
  await two.h.command({ operation: "stop" });
  await Bun.write(join(two.box.path, "port.txt"), "user edit");
  const conflict = await two.h.command({
    operation: "rollback",
    checkpointId: (await two.h.status()).checkpointId,
  });
  expect(conflict.data).toMatchObject({ skipped: [{ path: "port.txt", reason: "conflict" }] });
  expect(await Bun.file(join(two.box.path, "port.txt")).text()).toBe("user edit");
  expect(await Bun.file(join(three.box.path, "port.txt")).text()).toBe(String(three.box.port));
  expect(await Bun.file(join(cwd, "port.txt")).exists()).toBe(false);
}, 20000);
