import { afterEach, expect, test } from "bun:test";
import { composerDrafts, writeComposerDraft } from "../../ui/src/lib/composer/drafts.svelte";
import { listenCards } from "../../ui/src/lib/run/card-intents";
import {
  answerApproval,
  cancelToolCall,
  compactContext,
  controlCompaction,
  stopJob,
} from "../../ui/src/lib/run/intents";
import { RunStore } from "../../ui/src/lib/run.svelte";
import type { AgentCommand, AgentEvent, AgentInfo } from "../../ui/src/lib/types";

const defaults: AgentInfo = {
  cwd: "/project",
  project: "Project",
  branch: "main",
  user: "User",
  provider: "relay",
  model: "default",
  contextWindow: 128000,
  maxOutputTokens: 4096,
  providers: [],
};
const originalWindow = globalThis.window;
let stopCards = () => {};
afterEach(async () => {
  await Bun.sleep(1);
  stopCards();
  globalThis.window = originalWindow;
});

function harness() {
  const listeners = new Set<(event: AgentEvent) => void>();
  const calls: AgentCommand[] = [];
  globalThis.window = Object.assign(new EventTarget(), {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        send(command: AgentCommand) {
          calls.push(command);
          if (!("requestId" in command) || command.type === "run") return;
          const events =
            command.type === "sessions.get"
              ? [{ type: "session.titled", sessionId: command.id, title: "Stored" }]
              : undefined;
          queueMicrotask(() => {
            for (const listener of listeners)
              listener({
                type: "response",
                requestId: command.requestId as string,
                ok: true,
                ...(events ? { events: events as AgentEvent[] } : {}),
              });
          });
        },
      },
    },
  }) as unknown as Window & typeof globalThis;
  const store = new RunStore();
  store.handle({ type: "status", ...defaults });
  stopCards = listenCards(store);
  return { store, calls };
}

/** A main chat at work with a second one beside it, also at work. */
function pair() {
  const h = harness();
  h.store.ensureSession("main");
  h.store.start("in the main chat");
  const side = h.store.side.open("beside");
  side.submit("in the side chat");
  return { ...h, side };
}

const approval = (sessionId: string): AgentEvent => ({
  type: "approval.requested",
  sessionId,
  approval: {
    id: `ask-${sessionId}`,
    tool: "bash",
    action: "bash",
    target: "test",
    arguments: [],
    reason: "test",
    createdAt: 0,
    expiresAt: 1,
  },
});

test("an event reaches only the chat it belongs to", () => {
  const { store, side } = pair();
  store.handle({ type: "session.titled", sessionId: "beside", title: "Side", source: "auto" });
  store.handle(approval("beside"));
  expect(side.view.title).toBe("Side");
  expect(store.view.title).not.toBe("Side");
  expect(store.view.thread.items.some((item) => item.kind === "approval")).toBe(false);
  store.handle({ type: "session.titled", sessionId: "main", title: "Main", source: "auto" });
  expect(side.view.title).toBe("Side");
});

test("approval, stop, compact and card actions of a side chat leave the main one alone", async () => {
  const { store, calls, side } = pair();
  store.handle(approval("beside"));
  calls.length = 0;
  answerApproval("beside", "ask-beside", "allow_once");
  controlCompaction("beside", "stop");
  compactContext("beside");
  cancelToolCall("beside", "call");
  stopJob("beside", "job");
  side.compact();
  expect(calls.map((command) => command.type).sort()).toEqual([
    "approval.respond",
    "context.compact",
    "context.compact",
    "jobs.stop",
    "stop",
    "tool.cancel",
  ]);
  for (const command of calls) expect(command).toMatchObject({ sessionId: "beside" });
  // A card of a chat whose tab is gone must not fall through to the main one.
  calls.length = 0;
  store.side.close("beside");
  compactContext("beside");
  controlCompaction("beside", "stop");
  expect(calls).toEqual([]);
});

test("a new side chat starts under its own id and leaves the core's focus alone", () => {
  const { calls, side } = pair();
  const runs = calls.filter((command) => command.type === "run");
  expect(runs.map((command) => [command.sessionId, command.background])).toEqual([
    ["main", undefined],
    ["beside", true],
  ]);
  expect(side.loaded).toBe(true);
  expect(calls.some((command) => command.type === "sessions.get")).toBe(false);
});

test("a stored chat is read beside, and let go while the main chat shows it", async () => {
  const { store } = harness();
  const summary = { id: "old", title: "Old", updatedAt: "2026-01-01T00:00:00Z" };
  store.sessions = [summary as (typeof store.sessions)[number]];
  const side = store.side.open("old");
  side.sync();
  expect(side.submit("too early")).toBe(false);
  await Bun.sleep(1);
  expect([side.loaded, side.view.title]).toEqual([true, "Stored"]);
  store.ensureSession("old");
  side.sync();
  expect([side.elsewhere, side.loaded, side.submit("twice")]).toEqual([true, false, false]);
  store.newTask();
  side.sync();
  await Bun.sleep(1);
  expect(side.loaded).toBe(true);
});

test("the draft of one chat never shows in the other", () => {
  const { store } = harness();
  store.ensureSession("main");
  const side = store.side.open("beside");
  expect(side.draft).not.toBe(composerDrafts.task);
  writeComposerDraft("for the side", [], side.draft);
  writeComposerDraft("for the main");
  expect(composerDrafts.values[side.draft]).toBe("for the side");
  expect(composerDrafts.values[composerDrafts.task]).toBe("for the main");
});
