import { expect, test } from "bun:test";
import type { TwinActivity } from "../../shared/twin-activity";
import "../helpers/svelte-runes";

const { TaskView } = await import("../../ui/src/lib/run/view.svelte");

test("Twin dialogue replays through the real task view, settles running states and resets with the task", () => {
  const view = new TaskView({ checkpointSaved() {} });
  const activity: TwinActivity = {
    phase: "final",
    state: "running",
    emotion: "calm",
    voice: "",
    instructions: "",
    entryIds: [],
    corrections: 0,
    provider: "test",
    model: "model",
  };
  view.apply({ type: "twin.activity", sessionId: "task", activity });
  expect(view.twin.busy).toBe(true);
  view.apply({
    type: "twin.activity",
    sessionId: "task",
    activity: {
      ...activity,
      state: "revise",
      emotion: "angry",
      voice: "Снова не то. Сделай как просил.",
      instructions: "Use the requested structure.",
      corrections: 1,
      usage: { input: 20, output: 10, cached: 5 },
    },
  });
  expect(view.twin.items).toHaveLength(1);
  expect(view.twin.latest?.voice).toBe("Снова не то. Сделай как просил.");
  expect(view.twin.busy).toBe(false);
  expect(view.usage.total).toMatchObject({ input: 20, output: 10, cached: 5 });
  view.apply({
    type: "twin.activity",
    sessionId: "task",
    activity: { ...activity, phase: "question" },
  });
  view.coreLost();
  expect(view.twin.latest?.state).toBe("cancelled");
  view.reset();
  expect(view.twin.items).toHaveLength(0);
});

test("Twin chat messages carry actor='twin' across session.started and steer.applied without overwriting task title", () => {
  const view = new TaskView({ checkpointSaved() {} });
  view.apply({
    type: "session.started",
    sessionId: "task",
    provider: "test",
    model: "model",
    prompt: "Build the checkout flow",
  });
  expect(view.title).toBe("Build the checkout flow");
  view.apply({
    type: "steer.applied",
    sessionId: "task",
    text: "Блядь, опять модалка? Убирай нахрен, делай инлайн прямо в форме.",
    actor: "twin",
  });
  view.apply({
    type: "session.started",
    sessionId: "task",
    provider: "test",
    model: "model",
    prompt: "В саммари написали что готово, а валидацию забыли. Доделывай.",
    actor: "twin",
  });
  const messages = view.thread.items.filter((item) => item.kind === "message");
  expect(messages).toHaveLength(3);
  expect(messages[0]?.actor).toBeUndefined();
  expect(messages[1]).toMatchObject({
    actor: "twin",
    text: "Блядь, опять модалка? Убирай нахрен, делай инлайн прямо в форме.",
  });
  expect(messages[2]).toMatchObject({
    actor: "twin",
    text: "В саммари написали что готово, а валидацию забыли. Доделывай.",
  });
  expect(view.title).toBe("Build the checkout flow");
});

test("stopping settles running Twin activity and stale acceptance so the Stop button clears", async () => {
  const { SessionTwinDriver } = await import("../../src/app/session-twin");
  const { RunBudget } = await import("../../src/core/session/budget");
  const { SessionStateSchema } = await import("../../shared/session-state");
  const { TwinSnapshotSchema } = await import("../../shared/twin");
  const { WorkerAcceptanceSchema } = await import("../../shared/worker-assignment");

  const view = new TaskView({ checkpointSaved() {} });
  const emitted: import("../../src/core/types").Event[] = [];
  const started = Promise.withResolvers<void>();
  let aborted = false;

  const driver = new SessionTwinDriver({
    sessionId: () => "task",
    ledger: new RunBudget({}),
    emit(event) {
      emitted.push(event);
      if ("sessionId" in event && typeof event.sessionId === "string") {
        view.apply(event as Parameters<typeof view.apply>[0]);
      }
    },
    sendToChat: async () => undefined,
    twin: {
      async get() {
        return TwinSnapshotSchema.parse({
          enabled: true,
          entries: [
            {
              id: "t1",
              kind: "preference",
              summary: "Keep it direct",
              content: "Stay concise",
              appliesWhen: "Always",
              voice: "Keep it short",
              reaction: "like",
              strength: 2,
              revision: 1,
              updatedAt: new Date().toISOString(),
              evidence: [
                {
                  sourceId: "flecten",
                  sessionId: "task",
                  reference: "session:task",
                  quote: "Keep it short",
                  digest: "a".repeat(64),
                },
              ],
            },
          ],
          candidates: [],
          sources: [],
          training: {
            state: "idle",
            message: "",
            sessions: 0,
            messages: 0,
            usage: { input: 0, output: 0, cached: 0 },
            provider: "",
            model: "",
          },
          limits: { maxCandidates: 50, maxProfileEntries: 100 },
        });
      },
      delegate(_input, signal) {
        started.resolve();
        return new Promise((_resolve, reject) => {
          signal.addEventListener(
            "abort",
            () => {
              aborted = true;
              reject(new Error("aborted"));
            },
            { once: true },
          );
        });
      },
    },
  });

  // Passive reads do not spam checkpoints; 6 mutating tool steps trigger a checkpoint review.
  const toolEvent = (id: string, name: string) => ({
    type: "tool.finished" as const,
    sessionId: "task",
    call: { id, name, args: { path: "a.ts" } },
    result: { ok: true, output: "ok" },
  });
  driver.note(toolEvent("r1", "read"));
  driver.note(toolEvent("r2", "read"));
  expect(driver.isBusy()).toBe(false);
  for (let step = 1; step <= 6; step += 1) {
    driver.note(toolEvent(`w${step}`, "write"));
  }
  await started.promise;

  expect(driver.isBusy()).toBe(true);
  expect(view.twin.busy).toBe(true);
  expect(view.busy).toBe(true);

  // Stopping emits a cancelled Twin activity so TaskView.busy immediately clears.
  driver.stop();
  expect(aborted).toBe(true);
  expect(driver.isBusy()).toBe(false);
  expect(view.twin.busy).toBe(false);
  expect(view.twin.latest?.state).toBe("cancelled");
  expect(view.busy).toBe(false);
  expect(emitted.at(-1)).toMatchObject({
    type: "twin.activity",
    activity: { phase: "checkpoint", state: "cancelled" },
  });

  // Attaching status with twin.running=false also clears a dangling historical running activity.
  view.apply({
    type: "twin.activity",
    sessionId: "task",
    activity: {
      phase: "checkpoint",
      state: "running",
      emotion: "calm",
      voice: "",
      instructions: "",
      entryIds: [],
      corrections: 0,
      provider: "",
      model: "",
    },
  });
  expect(view.busy).toBe(true);
  view.attach({
    sessionId: "task",
    sessionState: SessionStateSchema.parse({
      sessionId: "task",
      epoch: "core",
      revision: 1,
      phase: "stopped",
      running: false,
      interrupted: false,
      turns: 1,
      queue: [],
      approvals: [],
      jobs: [],
    }),
    twin: { running: false },
  } as unknown as Parameters<typeof view.attach>[0]);
  expect(view.twin.busy).toBe(false);
  expect(view.busy).toBe(false);

  // Worker finishing stopped settles a stale running acceptance phase too.
  view.apply({
    type: "worker.acceptance",
    sessionId: "task",
    acceptance: WorkerAcceptanceSchema.parse({
      taskId: "w1",
      legacy: false,
      assignment: {
        objective: "Check repo",
        userConstraints: [],
        expectedOutputs: ["Summary"],
        acceptanceCriteria: [
          { id: "r", description: "Done", evidenceRequirement: "model_assertion" },
        ],
      },
      phase: "running",
      directions: [],
      criteria: [{ id: "r", status: "open" }],
    }),
  });
  view.apply({
    type: "worker.event",
    sessionId: "task",
    event: {
      type: "session.started",
      sessionId: "task_worker",
      provider: "test",
      model: "model",
      prompt: "Check repo",
    },
  });
  expect(view.worker.running).toBe(true);
  view.apply({
    type: "worker.event",
    sessionId: "task",
    event: {
      type: "session.finished",
      sessionId: "task_worker",
      result: {
        sessionId: "task_worker",
        pass: false,
        stopReason: "stopped",
        summary: "",
        turns: 1,
        usage: { input: 0, output: 0, cached: 0 },
      },
    },
  });
  expect(view.worker.running).toBe(false);
  expect(view.busy).toBe(false);
  driver.dispose();
});
