import { afterEach, expect, test } from "bun:test";
import "../helpers/svelte-runes";
import { MAX_INLINE_IMAGES } from "../../shared/inline-images";
import { sessionHandlers } from "../../src/app/server-session-handlers";
import type { AppService } from "../../src/app/service";
import type { AgentCommand } from "../../ui/src/lib/agent-protocol";

const { RunStore } = await import("../../ui/src/lib/run.svelte");
const { consumeComposerFocus } = await import("../../ui/src/lib/ui-polish");
const { toast } = await import("../../ui/src/lib/toast.svelte");
const { setComposerTask } = await import("../../ui/src/lib/composer/drafts.svelte");

const original = globalThis.window;
const images = Array.from({ length: MAX_INLINE_IMAGES + 1 }, (_, index) => ({
  start: index * 7,
  path: "a.png",
  label: `Image ${index + 1}`,
}));

function renderer() {
  const sent: AgentCommand[] = [];
  globalThis.window = {
    desktop: {
      agent: {
        send(command: AgentCommand) {
          sent.push(command);
          return true;
        },
        onEvent: () => () => {},
      },
    },
  } as unknown as Window & typeof globalThis;
  return { store: new RunStore(), sent };
}

afterEach(() => {
  consumeComposerFocus();
  setComposerTask("current");
  toast.dispose();
  toast.items = [];
  globalThis.window = original;
});

test("send, queue and steer check the whole inline image collection before touching run state", () => {
  const { store, sent } = renderer();
  const text = "@a.png ".repeat(images.length);
  expect(store.start(text, ["a.png"], [], false, images)).toBe(false);
  expect(store.submit(text, "queue", ["a.png"], [], images)).toBe(false);
  expect(store.submit(text, "queue", [], [], [{ start: -1, path: "a.png" }])).toBe(false);
  expect(store.sessionId()).toBeNull();
  expect(store.view.thread.items).toHaveLength(0);
  expect(store.busy).toBe(false);
  expect(sent).toEqual([]);
  expect(toast.items.length).toBeGreaterThan(0);

  // The limit counts references, not the separate cap on binary attachments.
  expect(store.submit(text.slice(7), "queue", ["a.png"], [], images.slice(0, -1))).toBe(true);
  expect(store.busy).toBe(true);
  expect(store.submit(text, "queue", ["a.png"], [], images)).toBe(false);
  expect(store.submit(text, "steer", ["a.png"], [], images)).toBe(false);
  expect(store.view.pendingSend).toBe(true);
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ type: "run", inlineImages: images.slice(0, -1) });
});

test("only the matching refusal rolls back the optimistic message, even after another event", () => {
  const { store, sent } = renderer();
  expect(store.submit("First")).toBe(true);
  const first = sent[0];
  if (
    first?.type !== "run" ||
    !first.clientId ||
    !("requestId" in first) ||
    typeof first.requestId !== "string" ||
    !first.sessionId
  )
    throw new Error("Missing run correlation");
  const refused = { type: "response", ok: false, error: "refused" } as const;
  const failure = {
    type: "error",
    code: "run_failed",
    message: "failed",
    sessionId: first.sessionId,
    clientId: first.clientId,
  } as const;
  // A prior status read can land while the new command is being validated.
  store.view.applyState({
    sessionId: first.sessionId,
    epoch: "existing",
    revision: 3,
    phase: "idle",
    running: false,
    interrupted: false,
    turns: 0,
    queue: [],
    approvals: [],
    jobs: [],
  });
  store.handle({ ...refused, requestId: "unrelated" });
  store.handle({ ...failure, sessionId: "other" });
  store.handle({ ...failure, clientId: "other" });
  store.handle({ type: "error", code: "invalid_input", message: "other command" });
  expect(store.view.pendingSend).toBe(true);
  expect(store.view.live).toBe(true);
  expect(store.view.thread.items[0]).toMatchObject({ kind: "message", text: "First" });

  store.handle({ ...refused, requestId: first.requestId });
  expect(store.busy).toBe(false);
  expect(store.view.live).toBe(false);
  expect(store.view.thread.items.map((item) => item.kind)).toEqual(["error", "error"]);
  expect(store.view.thread.items[0]).toMatchObject({ text: "other command" });
  expect(store.submit("Retry")).toBe(true);
  const retry = sent[1];
  if (retry?.type !== "run" || !retry.clientId) throw new Error("Missing retry");
  store.handle({ ...refused, requestId: first.requestId });
  store.handle(failure);
  expect(store.view.thread.items.at(-1)).toMatchObject({ kind: "message", text: "Retry" });
  expect(store.busy).toBe(true);
  store.handle({ ...failure, clientId: retry.clientId });
  expect(store.busy).toBe(false);
  expect(store.view.thread.items.at(-1)).toMatchObject({ kind: "error", text: "failed" });
  expect(store.submit("Try again")).toBe(true);
});

test("a refusal after navigation cannot roll back the next chat", () => {
  const { store, sent } = renderer();
  expect(store.submit("Previous chat")).toBe(true);
  const first = sent[0];
  if (first?.type !== "run" || !first.clientId) throw new Error("Missing client ID");
  store.newTask();
  expect(store.submit("Current chat")).toBe(true);
  store.handle({
    type: "response",
    requestId: first.clientId,
    ok: false,
    error: "prior rejection",
  });
  expect(store.view.pendingSend).toBe(true);
  expect(store.view.thread.items).toHaveLength(1);
  expect(store.view.thread.items[0]).toMatchObject({ kind: "message", text: "Current chat" });
});

test("invalid raw run IPC reports a tagged failure or one negative response, never starts a run", () => {
  const sent: unknown[] = [];
  const errors: unknown[] = [];
  const app = {
    session: { send: async (command: unknown) => sent.push(command) },
  } as unknown as AppService;
  const handlers = sessionHandlers(app, (_, context) => errors.push(context));
  const context = { sessionId: "s1", clientId: "c1" };
  const command = { type: "run", ...context, prompt: "raw", inlineImages: images };
  expect(handlers.run(command)).toBeUndefined();
  expect(errors).toEqual([context]);
  expect(() => handlers.run({ ...command, requestId: "request" })).toThrow();
  expect(handlers.run({ ...command, sessionId: undefined })).toBeUndefined();
  expect(handlers.run({ ...command, clientId: undefined })).toBeUndefined();
  expect(errors).toEqual([context, { clientId: "c1" }, { sessionId: "s1" }]);
  expect(sent).toEqual([]);
});
