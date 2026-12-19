import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TwinDecision, TwinDelegateInput, TwinSnapshot } from "../../shared/twin";
import { createConversation } from "../../src/app/conversation";
import { conversationOptions } from "../../src/app/conversation-options";
import type { TwinRuntime } from "../../src/app/session-twin";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { SessionOptions } from "../../src/core/session/options";
import type { Event } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

const cleanups: Array<() => Promise<void>> = [];
afterEach(async () => {
  for (const fn of cleanups.splice(0)) await fn();
});

async function until(predicate: () => boolean, label = "condition") {
  const deadline = Date.now() + 5_000;
  while (!predicate()) {
    if (Date.now() > deadline) throw new Error(`Timed out waiting for ${label}`);
    await Bun.sleep(5);
  }
}

const call = (name: string, args: unknown, id: string = crypto.randomUUID()): ModelEvent[] => [
  { type: "tool_call", name, args, id },
  { type: "done", reason: "tool_use" },
];
const text = (delta: string): ModelEvent[] => [
  { type: "text", delta },
  { type: "done", reason: "end" },
];

const emptyEnabledSnapshot = (): TwinSnapshot => ({
  enabled: true,
  sources: [],
  candidates: [],
  entries: [],
  training: {
    state: "idle",
    message: "",
    sessions: 0,
    messages: 0,
    usage: { input: 0, output: 0, cached: 0 },
    provider: "",
    model: "",
  },
  limits: { maxCandidates: 12, maxProfileEntries: 200 },
});

async function chat(twin: TwinRuntime, talkerScript: ModelEvent[][], workerScript: ModelEvent[][]) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-twin-async-"));
  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });
  const talker = scriptedProvider(talkerScript);
  const scripted = scriptedProvider(workerScript);
  // A real Worker takes longer than the Talker's status line.
  const worker: typeof scripted = {
    ...scripted,
    async *stream(request, signal) {
      await Bun.sleep(80);
      yield* scripted.stream(request, signal);
    },
  };
  const session = await createConversation(
    {
      cwd,
      sessionId: "s_twin_async",
      provider: talker,
      providerId: "fake",
      model: "fake",
      tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
      system: "unused",
      limits: config.tools,
      maxOutputTokens: 2000,
      context: { window: 100_000, reserve: 2000 },
      loop: config.loop,
      logDir: (id) => join(cwd, id, "logs"),
    },
    {
      events: [],
      twin,
      configure: async (current, execute) => {
        const roles = await conversationOptions(current, config, [], execute);
        return {
          talker: { ...roles.talker, provider: talker },
          worker: { ...roles.worker, provider: worker },
        };
      },
    },
  );
  const events: Event[] = [];
  session.subscribe((event) => events.push(event));
  cleanups.push(async () => {
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  });
  return { session, events, talker, worker };
}

const answer = (verdict: "pass" | "revise", voice: string, instructions = ""): TwinDecision => ({
  verdict,
  voice,
  instructions,
  entryIds: [],
  areas: [],
  emotion: verdict === "pass" ? "pleased" : "angry",
  usage: { input: 30, output: 15, cached: 0 },
  provider: "test",
  model: "test",
});

test("The result reaches the chat while Twin is still looking, and its remark arrives as my message", async () => {
  const looks: TwinDelegateInput[] = [];
  const first = Promise.withResolvers<TwinDecision>();
  const { session, events, talker } = await chat(
    {
      get: async () => emptyEnabledSnapshot(),
      delegate: async (input) => {
        looks.push(input);
        return looks.length === 1 ? first.promise : answer("pass", "Теперь всё на месте.");
      },
    },
    [
      call("worker", { operation: "start", task: "Add a heading." }),
      text("<status><p>Запустил.</p></status>"),
      text("<summary><p>Готово, экран собран.</p></summary>"),
      call("worker", { operation: "start", task: "Add the missing heading." }),
      text("<status><p>Добавляю заголовок.</p></status>"),
      text("<summary><p>Заголовок на месте.</p></summary>"),
    ],
    [
      text("<summary>Draft without the heading.</summary>"),
      text("<summary>Added the heading.</summary>"),
    ],
  );
  await session.send({ type: "run", prompt: "Добавь заголовок", difficulty: "persistent" });
  await until(
    () => events.some((e) => e.type === "message.finished" && e.text.includes("экран собран")),
    "result shown before Twin answered",
  );
  expect(looks).toHaveLength(1);
  expect(looks[0]).toMatchObject({ phase: "final", chatId: "s_twin_async" });
  expect(looks[0]?.directive).toContain("I chose Persistent difficulty");
  expect(looks[0]?.directive).toContain("Own the outcome");
  expect(events.some((e) => e.type === "worker.event" && e.event.type === "subagent.started")).toBe(
    false,
  );
  expect(looks[0]?.result).toContain("Draft without the heading");
  expect(
    events.some((e) => e.type === "worker.acceptance" && e.acceptance.phase === "accepted"),
  ).toBe(true);
  // Finished work never shows as fully approved before Twin has looked.
  const progress = () => events.flatMap((e) => (e.type === "task.progress" ? [e.progress] : []));
  expect(progress().some((p) => p.value === 1)).toBe(false);

  first.resolve(answer("revise", "Я просил заголовок.", "Добавь заголовок на экран."));
  await until(
    () => events.some((e) => e.type === "message.finished" && e.text.includes("на месте")),
    "second result",
  );
  await until(() => looks.length === 2, "second look");
  expect(events.some((e) => e.type === "session.started" && e.actor === "twin")).toBe(true);
  expect(JSON.stringify(talker.requests[3]?.messages)).toContain("Я просил заголовок.");
  await until(() => progress().at(-1)?.status === "complete", "approved progress");
  expect(progress().at(-1)).toMatchObject({ value: 1, reviewed: true });
});

test("A Twin that cannot answer leaves finished work finished", async () => {
  const { session, events } = await chat(
    {
      get: async () => emptyEnabledSnapshot(),
      delegate: async () => {
        throw new Error("provider returned 502");
      },
    },
    [
      call("worker", { operation: "start", task: "Do it." }),
      text("<status><p>Запустил.</p></status>"),
      text("<summary><p>Готово.</p></summary>"),
    ],
    [text("<summary>Done.</summary>")],
  );
  await session.send({ type: "run", prompt: "Сделай" });
  await until(
    () => events.some((e) => e.type === "message.finished" && e.text.includes("Готово")),
    "result",
  );
  const status = (await session.send({ type: "status" })) as {
    worker: { result?: { pass: boolean } };
  };
  expect(status.worker.result?.pass).toBe(true);
  expect(events.some((e) => e.type === "twin.activity" && e.activity.state === "error")).toBe(true);
});

test("2.8: Twin mid-work checkpoint in conversation steers only Worker and reopens acceptance", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-p0-twin-cp-"));
  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });
  let checkpointFired = false;
  const twin: TwinRuntime = {
    async get() {
      return emptyEnabledSnapshot();
    },
    async delegate(input) {
      if (input.phase === "checkpoint") {
        checkpointFired = true;
        return {
          verdict: "revise",
          voice: "Не плоди лишние файлы.",
          instructions: "Keep everything in one file.",
          entryIds: [],
          areas: [],
          emotion: "angry",
          usage: { input: 20, output: 10, cached: 0 },
          provider: "test",
          model: "test",
        };
      }
      return {
        verdict: "pass",
        voice: "Хорошо.",
        instructions: "",
        entryIds: [],
        areas: [],
        emotion: "pleased",
        usage: { input: 20, output: 10, cached: 0 },
        provider: "test",
        model: "test",
      };
    },
  };

  const talker = scriptedProvider([
    call("worker", { operation: "start", task: "Create files." }),
    text("<status><p>Создаю.</p></status>"),
    text("<summary><p>Готово.</p></summary>"),
  ]);
  const worker = scriptedProvider([
    call("write", { path: "f1.txt", content: "1" }),
    call("write", { path: "f2.txt", content: "2" }),
    call("write", { path: "f3.txt", content: "3" }),
    call("write", { path: "f4.txt", content: "4" }),
    call("write", { path: "f5.txt", content: "5" }),
    call("write", { path: "f6.txt", content: "6" }),
    call("write", { path: "f7.txt", content: "7" }),
    text("<summary>Consolidated into one file.</summary>"),
  ]);

  const events: Event[] = [];
  const options: SessionOptions = {
    cwd,
    sessionId: "s_twin_cp",
    provider: talker,
    providerId: "fake",
    model: "fake",
    tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
    system: "unused",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100_000, reserve: 2000 },
    loop: config.loop,
    logDir: (id) => join(cwd, id, "logs"),
  };
  const session = await createConversation(options, {
    events: [],
    twin,
    configure: async (current, execute) => {
      const roles = await conversationOptions(current, config, [], execute);
      return {
        talker: { ...roles.talker, provider: talker },
        worker: { ...roles.worker, provider: worker },
      };
    },
  });
  session.subscribe((event) => events.push(event));
  cleanups.push(async () => {
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  });

  await session.send({ type: "run", prompt: "Сделай файлы" });
  await until(
    () => events.some((event) => event.type === "message.finished" && event.complete),
    "checkpoint conversation completion",
  );
  expect(checkpointFired).toBe(true);
  const reopened = events.some(
    (e) =>
      e.type === "worker.acceptance" &&
      e.acceptance.revision >= 1 &&
      e.acceptance.directions.some((d) => d.includes("Keep everything in one file.")),
  );
  expect(reopened).toBe(true);
  expect(events.some((e) => e.type === "steer.applied" && e.actor === "twin")).toBe(false);
});
