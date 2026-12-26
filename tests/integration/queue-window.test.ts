import { afterEach, beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { isSessionEvent } from "../../ui/src/lib/run/attach";
import type { AgentCommand, AgentEvent, AgentInfo } from "../../ui/src/lib/types";
import type * as Ui from "../fixtures/session-state-ui";
import { fakeAgent } from "../helpers/agent-app";
import "../helpers/svelte-runes";

setDefaultTimeout(60_000);

const ui = (await import("../fixtures/session-state-ui")) as typeof Ui;
const originalWindow = globalThis.window;
const fake = fakeAgent();
beforeEach(() => fake.setUp());
afterEach(async () => {
  globalThis.window = originalWindow;
  ui.toast.dispose();
  await fake.tearDown();
});

/** The store of a window in front of the built agent. Commands named in `fail` never arrive. */
async function chat() {
  const cwd = await fake.project();
  const { events, send } = await fake.start(cwd);
  const fail = new Set<string>();
  const listeners = new Set<(event: AgentEvent) => void>();
  globalThis.window = {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        async send({ type, requestId, ...input }: AgentCommand & { requestId: string }) {
          const reply = await (fail.has(type) ? Promise.reject("IPC failed") : send(type, input))
            // The window knows its answers by the id it gave.
            .catch((error: unknown) => ({ ok: false, error: String(error) }));
          for (const listener of listeners)
            listener({ ...reply, type: "response", requestId } as AgentEvent);
        },
      },
    },
  } as unknown as Window & typeof globalThis;
  const view = new ui.TaskView({ checkpointSaved() {} });
  const activity = new ui.TaskActivity();
  let shown = events.length;
  /** Shows what arrived, then waits until the window looks as expected. */
  const until = (done: () => boolean) =>
    fake.until(() => {
      for (; shown < events.length; shown += 1) {
        const event = events[shown];
        if (!event || !isSessionEvent(event) || event.type === ("response" as string)) continue;
        activity.apply(event);
        view.apply(event);
      }
      return done();
    });
  const skip = () => {
    shown = events.length;
  };
  return { cwd, send, fail, view, activity, until, skip, events };
}

test("a queued message sent now is shown at once and delivered once, at the next step", async () => {
  const sessionId = "s-send";
  const { cwd, send, fail, view, until } = await chat();
  const commands = new ui.TaskCommands(view, () => sessionId);
  const history = new ui.MessageHistory({
    view,
    sessionId: () => sessionId,
    connected: () => true,
    modelReady: () => Promise.resolve(),
    reasoning: () => "auto",
    difficulty: () => "standard",
    reload: () => Promise.resolve(),
  });
  const messages = () =>
    history.items.filter((item) => item.kind === "message").map((item) => item.text);
  const waiting = "until [ -e go ]; do sleep 0.05; done";
  fake.script = [
    { tool: "bash", args: { command: waiting } },
    { say: "<summary>handled urgent</summary>" },
    { say: "<summary>handled queued</summary>" },
  ];
  await send("run", { sessionId, prompt: "initial" });
  await until(() => view.thread.items.some((item) => item.kind === "run"));
  await send("queue.add", { sessionId, id: "q1", text: "stay queued" });
  await send("queue.add", { sessionId, id: "q2", text: "send right now" });
  await until(() => view.queued.length === 2);

  fail.add("queue.send");
  await commands.sendQueued("q2");
  expect(view.queued.map((item) => item.id)).toEqual(["q1", "q2"]);
  expect(view.dispatched).toHaveLength(0);
  fail.clear();

  await commands.sendQueued("q2");
  await until(() => view.queued.length === 1);
  expect(fake.script).toHaveLength(2);
  expect(view.dispatched).toMatchObject([
    { kind: "message", queueId: "q2", pendingDelivery: true, text: "send right now" },
  ]);
  expect(messages()).toEqual(["initial", "send right now"]);
  expect(history.blocked).toBe(true);

  await writeFile(join(cwd, "go"), "");
  // The window shows the next message before its run asks the model.
  await until(() => messages().length === 3 && !view.busy && !fake.script.length);
  // Each message reaches the model once: this is its last conversation.
  for (const text of ["send right now", "stay queued"])
    expect(fake.history.split(text)).toHaveLength(2);
  expect(view.queued).toHaveLength(0);
  expect(view.dispatched).toHaveLength(0);
  expect(messages()).toEqual(["initial", "send right now", "stay queued"]);
});

test("a failed command changes nothing, and a window that comes back agrees with the agent", async () => {
  const sessionId = "s-state";
  const { send, fail, view, activity, until, skip, events } = await chat();
  const commands = new ui.TaskCommands(view, () => sessionId);
  fake.script = [{ tool: "bash", args: { command: "git push --force origin main" } }];
  await send("run", { sessionId, prompt: "ask first" });
  const asked = () => view.thread.items.find((item) => item.kind === "approval");
  await until(() => asked() !== undefined);
  await send("queue.add", { sessionId, id: "q1", text: "original" });
  await until(() => view.queued.length === 1);
  const approval = asked();
  if (approval?.kind !== "approval") throw new Error("approval missing");
  const revision = view.state?.revision;
  for (const type of ["queue.edit", "queue.remove", "approval.respond"]) fail.add(type);
  await commands.editQueued("q1", "lost edit");
  await commands.removeQueued("q1");
  await commands.respondApproval(sessionId, approval.approval.id, "allow_once");
  expect(view.queued.map((item) => item.text)).toEqual(["original"]);
  expect(approval.state).toBe("pending");
  expect(activity.of(sessionId).approvals).toBe(1);
  expect(view.state?.revision).toBe(revision);
  fail.clear();
  await commands.editQueued("q1", "confirmed");
  await until(() => view.queued[0]?.text === "confirmed");

  view.coreLost();
  await send("stop", { sessionId });
  await fake.until(() => events.some((event) => event.type === "session.finished"));
  await send("queue.edit", { sessionId, id: "q1", text: "changed while disconnected" });
  const status = (await send("status", { sessionId })).state as AgentInfo;
  skip();
  view.reset();
  view.restore(events.filter(isSessionEvent));
  view.attach(status);
  const state = status.sessionState;
  if (!state) throw new Error("snapshot missing");
  activity.applyState(state);
  expect(view.phase).toBe("stopped");
  expect(view.busy).toBe(false);
  expect(view.queued.map((item) => item.text)).toEqual(["changed while disconnected"]);
  expect(activity.of(sessionId)).toMatchObject({ running: false, approvals: 0, jobs: 0 });
  expect(asked()).not.toMatchObject({ state: "pending" });

  await commands.removeQueued("q1");
  await until(() => view.queued.length === 0);
  // An older state changes nothing, and neither does one of the agent before a restart.
  view.applyState(state);
  expect(view.queued).toHaveLength(0);
  view.applyState({ ...state, epoch: "new-core", revision: 1, phase: "idle", queue: [] });
  view.applyState(state);
  expect(view.state?.epoch).toBe("new-core");
  expect(view.phase).toBe("idle");
});
