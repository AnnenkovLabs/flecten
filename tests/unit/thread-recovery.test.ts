import { expect, test } from "bun:test";
import "../helpers/svelte-runes";
import type { AgentEvent } from "../../ui/src/lib/types";

const { TaskView } = await import("../../ui/src/lib/run/view.svelte");
const { RunStore } = await import("../../ui/src/lib/run.svelte");
const sessionId = "chat";
const empty = "<!-- -->";
const start = {
  type: "session.started",
  sessionId,
  provider: "test",
  model: "test",
  role: "talker",
  internal: true,
} as const;
const finish = {
  type: "session.finished",
  sessionId,
  result: {
    sessionId,
    pass: false,
    stopReason: "end",
    summary: empty,
    turns: 1,
    usage: { input: 1, output: 1, cached: 0 },
  },
} as const;
const protocol = { type: "error", code: "protocol", message: "agent sent invalid JSON" } as const;
const message = (text: string): AgentEvent => ({
  type: "message.finished",
  sessionId,
  text,
  reasoning: "Inspect",
  toolCalls: [],
});

test("internal comment-only updates leave no answer or summary fallback on replay", () => {
  const view = new TaskView({ checkpointSaved() {} });
  view.restore([start, message(empty), finish]);
  expect(view.thread.items.filter((item) => item.kind === "answer")).toHaveLength(0);
  expect(view.thread.items.some((item) => item.kind === "run")).toBe(true);
});

test("streamed empty comments disappear without swallowing text, code or user messages", () => {
  const view = new TaskView({ checkpointSaved() {} });
  const thread = view.thread;
  thread.beginRun(empty);
  thread.appendText("<!--");
  thread.appendText(" -->");
  expect(thread.items.some((item) => item.kind === "answer" && item.text === empty)).toBe(false);
  thread.finishMessage(empty, "", []);
  expect(thread.items.map((item) => item.kind)).toEqual(["message"]);

  for (const silent of ["<!---->", "\n<!-- -->\n", "  <!-- -->  "]) {
    thread.appendText(silent);
    thread.finishMessage(silent, "", []);
    expect(thread.items.filter((item) => item.kind === "answer")).toHaveLength(0);
  }

  for (const text of [
    "`<!-- -->`",
    "    <!-- -->",
    "<!-- note -->",
    "Text <!-- -->",
    "<!-- -->\nProgress",
    "~~~html\n<!-- -->\n~~~",
  ]) {
    thread.appendText(text);
    thread.finishMessage(text, "", []);
    expect(thread.items.at(-1)).toMatchObject({ kind: "answer", text });
  }
});

test("discarded transport frames never label a running session stopped, real errors still appear", () => {
  const store = new RunStore();
  store.view.begin("Inspect");
  for (let i = 0; i < 4; i++) store.handle(protocol);
  expect(store.view.live).toBe(true);
  expect(store.view.thread.items.filter((item) => item.kind === "error")).toHaveLength(0);
  store.view.restore([protocol, start, message("Still working")]);
  expect(store.view.thread.items.at(-1)).toMatchObject({ kind: "answer", text: "Still working" });
  store.view.error({
    type: "error",
    sessionId,
    code: "provider_failed",
    message: "Provider failed",
  });
  expect(store.view.thread.items.filter((item) => item.kind === "error")).toMatchObject([
    { code: "provider_failed" },
  ]);
});
