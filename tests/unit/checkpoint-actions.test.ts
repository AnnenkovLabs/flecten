import { afterEach, expect, test } from "bun:test";
import { RunStore } from "../../ui/src/lib/run.svelte";
import { toast } from "../../ui/src/lib/toast.svelte";
import type { AgentCheckpoint, AgentCommand, AgentEvent } from "../../ui/src/lib/types";

type Restore = Extract<AgentCommand, { type: "checkpoint.restore" }>;
const originalWindow = globalThis.window;
afterEach(async () => {
  await Bun.sleep(1);
  globalThis.window = originalWindow;
  toast.dispose();
  toast.items = [];
});

function snapshot(sessionId: string, id: string): AgentCheckpoint {
  const now = new Date().toISOString();
  return {
    id,
    sessionId,
    label: "Edit notes",
    tool: "edit",
    createdAt: now,
    finalizedAt: now,
    files: [{ path: "notes.md" }],
    bytes: 41,
  };
}

function renderer() {
  const listeners = new Set<(event: AgentEvent) => void>();
  const restores: Restore[] = [];
  const requests: AgentCommand[] = [];
  const reply = (requestId: string, data: Partial<Extract<AgentEvent, { type: "response" }>>) => {
    for (const listener of listeners) listener({ type: "response", requestId, ok: true, ...data });
  };
  const data = { checkpoints: [] as AgentCheckpoint[], fail: false, conflict: false };
  let gate: { type: AgentCommand["type"]; release: (cb: () => void) => void } | undefined;
  function hold(type: AgentCommand["type"]) {
    const { promise, resolve } = Promise.withResolvers<() => void>();
    gate = { type, release: resolve };
    return promise;
  }
  const agent = {
    onEvent(listener: (event: AgentEvent) => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    send(command: AgentCommand) {
      if (!("requestId" in command)) return;
      requests.push(command);
      const { requestId } = command;
      if (command.type === "checkpoint.restore") restores.push(command);
      const respond = () => {
        if (command.type === "checkpoint.list")
          reply(requestId, { ok: !data.fail, checkpoints: data.checkpoints });
        else if (command.type === "checkpoint.restore")
          reply(requestId, {
            restore: {
              id: command.id,
              target: command.target,
              removed: [],
              unchanged: [],
              restored: data.conflict ? [] : ["notes.md"],
              skipped: data.conflict ? [{ path: "notes.md", reason: "conflict" }] : [],
            },
          });
        else reply(requestId, {});
      };
      if (command.type === gate?.type) {
        gate.release(respond);
        gate = undefined;
      } else respond();
    },
  };
  globalThis.window = Object.assign(new EventTarget(), {
    desktop: { agent },
  }) as unknown as Window & typeof globalThis;
  const run = new RunStore();
  run.connection = "ready";
  const first = run.ensureSession();
  const own = snapshot(first, "own");
  const foreign = snapshot("other", "foreign");
  data.checkpoints = [foreign, own];
  return { run, history: run.checkpoints, first, own, foreign, data, restores, requests, hold };
}

test("automatic restore uses only the selected task, not the project, blank task or another chat", async () => {
  const { run, first, history, requests, restores, data, own, foreign } = renderer();
  const partial = snapshot(first, "partial");
  delete partial.finalizedAt;
  const unowned = snapshot(first, "unowned");
  delete unowned.sessionId;
  data.checkpoints = [foreign, unowned, partial, own];
  await history.undo();
  expect(requests[0]).toMatchObject({ type: "checkpoint.list", sessionId: first });
  expect(restores).toHaveLength(1);
  expect(restores[0]).toMatchObject({
    sessionId: first,
    currentTaskOnly: true,
    id: own.id,
    target: "before",
  });
  run.newTask();
  expect(run.activeTask).toBe("current");
  expect(run.sessionId()).toBeNull();
  const count = requests.length;
  await history.undo();
  await history.redo();
  expect(requests).toHaveLength(count);
  run.ensureSession();
  await history.redo();
  await history.undo();
  expect(restores).toHaveLength(1);
});

test("failed or loading history is not actionable; a successful retry picks the newly finished edit", async () => {
  const { first, history, restores, data, hold, own } = renderer();
  await history.refresh();
  data.fail = true;
  await history.refresh();
  expect(history.status).toBe("error");
  expect(history.list).toContainEqual(own);
  await history.restore(own.id, "before");
  await history.undo();
  expect(restores).toHaveLength(0);

  const delayed = hold("checkpoint.list");
  const refreshing = history.refresh();
  const reply = await delayed;
  await history.undo();
  await history.restore(own.id, "before");
  expect(restores).toHaveLength(0);
  reply();
  await refreshing;
  data.fail = false;
  data.checkpoints = [snapshot(first, "latest"), own];
  await history.undo();
  expect(restores).toHaveLength(1);
  expect(restores[0]).toMatchObject({ id: "latest", target: "before" });
  data.fail = true;
  await history.refresh();
  await history.redo();
  expect(restores).toHaveLength(1);
  data.fail = false;
  await history.redo();
  expect(restores[1]).toMatchObject({
    id: "latest",
    target: "after",
    sessionId: first,
    currentTaskOnly: true,
  });
});

test("a missing or reassigned snapshot cannot be redone, even if still visible in manual History", async () => {
  const { history, data, restores, own } = renderer();
  await history.undo();
  data.checkpoints = [{ ...own, sessionId: "other" }];
  await history.redo();
  expect(restores).toHaveLength(1);
  await history.restore(own.id, "before");
  await history.redo();
  expect(restores).toHaveLength(2);
  expect(restores[1]?.currentTaskOnly).toBeUndefined();
});

test("a delayed lookup cannot follow navigation, a hidden workspace or a superseding refresh", async () => {
  const { history, run, restores, hold, first } = renderer();
  let visible = true;
  const pending = hold("checkpoint.list");
  const hidden = history.undo(() => visible);
  const respond = await pending;
  visible = false;
  respond();
  await hidden;

  const delayed = hold("checkpoint.list");
  const stale = history.undo();
  await history.refresh();
  (await delayed)();
  await stale;

  const lookup = hold("checkpoint.list");
  const old = history.undo();
  const opening = hold("sessions.get");
  const select = run.selectTask("other");
  (await lookup)();
  await old;
  await history.undo();
  (await opening)();
  await select;
  expect(run.sessionId()).not.toBe(first);
  expect(restores).toHaveLength(0);
});

test("late restore replies never open a conflict dialog or arm redo after leaving and returning", async () => {
  const { history, run, restores, hold, first, data } = renderer();
  data.conflict = true;
  const delayed = hold("checkpoint.restore");
  const undo = history.undo();
  const respond = await delayed;
  await history.undo();
  run.newTask();
  await run.selectTask(first);
  respond();
  await undo;
  expect(history.prompt).toBeNull();
  await history.redo();
  expect(restores).toHaveLength(1);
});

test("forced retry keeps automatic restore scoped and requires a freshly listed target", async () => {
  const { first, history, data, restores } = renderer();
  data.conflict = true;
  await history.undo();
  expect(history.prompt?.sessionId).toBe(first);
  data.fail = true;
  await history.refresh();
  await history.resolve({ overwrite: true, includeProtected: false });
  expect(restores).toHaveLength(1);
  data.fail = false;
  await history.undo();
  data.conflict = false;
  await history.resolve({ overwrite: true, includeProtected: false });
  expect(restores[2]).toMatchObject({
    currentTaskOnly: true,
    sessionId: first,
    force: true,
    paths: ["notes.md"],
  });
});

test("undo walks back through the steps of the chat and of its Worker, and redo walks forward", async () => {
  const { first, history, restores, data, own } = renderer();
  const worker = snapshot(`${first}_worker`, "worker");
  data.checkpoints = [worker, own];
  await history.undo();
  await history.undo();
  await history.undo();
  await history.redo();
  await history.redo();
  const asked = restores.map((restore) => [restore.id, restore.target, restore.currentTaskOnly]);
  expect(asked).toEqual([
    // The core knows only the chat's own steps as its own.
    ["worker", "before", false],
    ["own", "before", true],
    ["own", "after", true],
    ["worker", "after", false],
  ]);
});
