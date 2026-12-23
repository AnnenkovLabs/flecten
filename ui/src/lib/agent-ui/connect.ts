import { AgentUiEventSchema, type AgentUiResult } from "../../../../shared/agent-ui";
import { onAgentEvent, sendAgent } from "../desktop";
import { browser } from "../remote/state.svelte";
import { runAgentAction } from "./execute";
import type { AgentWindow } from "./window";

/** An event older than this comes from a replay after a reconnect. */
const STALE_MS = 60_000;
/** A phone or browser answers a moment later, so the desktop window is heard first. */
const REMOTE_ANSWER_DELAY_MS = 1_500;
const TYPING_MS = 5_000;

/** Validates one `agent.ui` event and runs it; null when there is nothing to answer. */
export async function answerAgentEvent(
  win: AgentWindow,
  input: unknown,
): Promise<AgentUiResult | null> {
  const parsed = AgentUiEventSchema.safeParse(input);
  if (!parsed.success) {
    const id = (input as { id?: unknown } | null)?.id;
    return typeof id === "string"
      ? { id, ok: false, error: "This window does not know that action. Update Flecten." }
      : null;
  }
  const { id, sessionId, sentAt, action } = parsed.data;
  if (Date.now() - sentAt > STALE_MS) return null;
  try {
    const data = await runAgentAction(win, sessionId, action);
    return data === undefined ? null : { id, ok: true, data };
  } catch (error) {
    return { id, ok: false, error: error instanceof Error ? error.message : String(error) };
  }
}

/** True while the person writes: recent input in a focused field that holds text. */
export function watchTyping(): { typing(): boolean; stop(): void } {
  let target: EventTarget | null = null;
  let at = 0;
  const written = (event: Event) => {
    if (
      event instanceof KeyboardEvent &&
      (event.key.length !== 1 || event.ctrlKey || event.metaKey)
    )
      return;
    target = event.target;
    at = Date.now();
  };
  document.addEventListener("input", written, true);
  document.addEventListener("keydown", written, true);
  return {
    typing() {
      const field = document.activeElement;
      if (!(field instanceof HTMLElement) || field !== target || Date.now() - at > TYPING_MS)
        return false;
      // The code editor and the terminal keep their text out of the focused element.
      if (field.closest(".monaco-editor, .xterm")) return true;
      const text = "value" in field ? String(field.value) : (field.textContent ?? "");
      return text.trim().length > 0;
    },
    stop() {
      document.removeEventListener("input", written, true);
      document.removeEventListener("keydown", written, true);
    },
  };
}

export function connectAgentWindow(win: Omit<AgentWindow, "typing">): () => void {
  const writing = watchTyping();
  const agent: AgentWindow = { ...win, typing: writing.typing };
  const off = onAgentEvent(async (event) => {
    if (event.type !== "agent.ui") return;
    const result = await answerAgentEvent(agent, event);
    if (!result) return;
    if (browser) await new Promise((resolve) => setTimeout(resolve, REMOTE_ANSWER_DELAY_MS));
    sendAgent({ type: "agent.ui.result", result });
  });
  return () => {
    off();
    writing.stop();
  };
}
