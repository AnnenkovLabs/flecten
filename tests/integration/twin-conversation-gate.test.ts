import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TwinDelegateInput, TwinSnapshot } from "../../shared/twin";
import { createConversation } from "../../src/app/conversation";
import { conversationOptions } from "../../src/app/conversation-options";
import { restoreWorkerResult } from "../../src/app/conversation-restore";
import type { TwinRuntime } from "../../src/app/session-twin";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { SessionOptions } from "../../src/core/session/options";
import type { Event } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { loadSessionMedia, saveSessionMedia } from "../../src/store/attachments";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

const ONE_PIXEL_PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l9sAAAAASUVORK5CYII=",
  "base64",
);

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

test("2.8: Talker+Worker Twin gates acceptance synchronously without Talker status thrashing, works with empty profile, forwards images, and restores without prepare", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-p0-twin-gate-"));
  const imagePath = join(cwd, "screen.png");
  await Bun.write(imagePath, ONE_PIXEL_PNG);
  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });

  const delegateCalls: TwinDelegateInput[] = [];
  const twin: TwinRuntime = {
    async get() {
      return emptyEnabledSnapshot();
    },
    async delegate(input) {
      delegateCalls.push(input);
      if (delegateCalls.length === 1) {
        return {
          verdict: "revise",
          voice: "Добавь заголовок на экран.",
          instructions: "Add the requested heading to the screen.",
          entryIds: [],
          emotion: "angry",
          usage: { input: 30, output: 15, cached: 0 },
          provider: "test",
          model: "test",
        };
      }
      return {
        verdict: "pass",
        voice: "Отлично, теперь всё на месте.",
        instructions: "",
        entryIds: [],
        emotion: "pleased",
        usage: { input: 30, output: 10, cached: 0 },
        provider: "test",
        model: "test",
      };
    },
  };

  const talker = scriptedProvider([
    call("worker", {
      operation: "start",
      task: "Inspect screen and add heading.",
      attachments: [{ path: imagePath, comment: "Check the top header area." }],
    }),
    text("<status><p>Запустил проверку.</p></status>"),
    text("<summary><p>Заголовок добавлен и проверен.</p></summary>"),
  ]);
  const worker = scriptedProvider([
    text("<summary>Initial draft without heading.</summary>"),
    text("<summary>Added the heading as requested.</summary>"),
  ]);

  const events: Event[] = [];
  const options: SessionOptions = {
    cwd,
    sessionId: "s_twin_gate",
    provider: talker,
    providerId: "fake",
    model: "fake",
    modalities: ["text", "image"],
    tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
    system: "unused",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100_000, reserve: 2000 },
    loop: config.loop,
    logDir: (id) => join(cwd, id, "logs"),
    saveMedia: (id, parts) => saveSessionMedia(cwd, id, parts),
    loadMedia: (id, refs) => loadSessionMedia(cwd, id, refs),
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

  await session.send({ type: "run", prompt: "Добавь заголовок", attachments: [imagePath] });
  await until(
    () => events.some((event) => event.type === "message.finished" && event.complete),
    "final Talker summary",
  );
  await Bun.sleep(40);

  // Twin reviewed Worker's output twice (revise -> pass), never Talker's <status> or internal <summary>.
  expect(delegateCalls).toHaveLength(2);
  expect(delegateCalls[0]?.phase).toBe("final");
  expect(delegateCalls[0]?.result).toContain("Initial draft without heading");
  expect(delegateCalls[0]?.images?.length).toBe(1);
  expect(delegateCalls[0]?.images?.[0]?.mediaType).toBe("image/png");
  expect(delegateCalls[1]?.result).toContain("Added the heading as requested");
  expect(worker.requests).toHaveLength(2);
  expect(talker.requests).toHaveLength(3);

  const passIndex = events.findIndex(
    (e) =>
      e.type === "twin.activity" && e.activity.phase === "final" && e.activity.state === "pass",
  );
  const acceptedIndex = events.findIndex(
    (e) => e.type === "worker.acceptance" && e.acceptance.phase === "accepted",
  );
  expect(passIndex).toBeGreaterThan(-1);
  expect(acceptedIndex).toBeGreaterThan(passIndex);

  const snapshots = events.filter((e) => e.type === "task.progress").map((e) => e.progress);
  expect(new Set(snapshots.map((p) => p.taskId)).size).toBe(1);
  expect(snapshots.some((p) => p.attention?.kind === "revising")).toBe(true);
  expect(snapshots.at(-1)).toMatchObject({
    status: "complete",
    value: 1,
    reviewed: true,
    check: "absent",
  });
  expect(
    events.findIndex((e) => e.type === "task.progress" && e.progress.value === 1),
  ).toBeGreaterThan(acceptedIndex);
  for (const [index, snapshot] of snapshots.entries()) {
    expect(snapshot.value).toBeGreaterThanOrEqual(snapshots[index - 1]?.value ?? 0);
  }

  // restoreWorkerResult detects unreviewed Twin run via checkpoint/final without prepare.
  const notices = new Map<string, string>();
  const interruptedEvents: Event[] = [
    {
      type: "session.started",
      sessionId: "s_restore",
      provider: "test",
      model: "test",
      prompt: "Do task",
    },
    {
      type: "worker.event",
      sessionId: "s_restore",
      event: {
        type: "session.finished",
        sessionId: "s_restore_worker",
        result: {
          sessionId: "s_restore_worker",
          pass: true,
          stopReason: "done",
          summary: "Done",
          turns: 1,
          usage: { input: 1, output: 1, cached: 0 },
        },
      },
    },
    {
      type: "twin.activity",
      sessionId: "s_restore",
      activity: {
        phase: "final",
        state: "running",
        emotion: "calm",
        voice: "",
        instructions: "",
        entryIds: [],
        corrections: 0,
        provider: "",
        model: "",
      },
    },
  ];
  const restored = restoreWorkerResult(
    interruptedEvents,
    interruptedEvents.flatMap((e) => (e.type === "worker.event" ? [{ event: e.event }] : [])),
    notices,
    true,
  );
  expect(restored?.pass).toBe(false);
  expect(notices.has("unconfirmed")).toBe(true);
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
