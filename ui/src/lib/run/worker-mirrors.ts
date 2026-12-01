import { t } from "../i18n.svelte";
import type { PendingToolCall, RunAction, ThreadItem } from "../types";

/** Maps every recorded execution tool call ID to its live reactive action for optional prose embeds. */
export function workerMirrors(items: readonly ThreadItem[]): ReadonlyMap<string, RunAction> {
  const map = new Map<string, RunAction>();
  for (const item of items) {
    if (item.kind === "worker") {
      for (const action of item.actions) map.set(action.id, action);
    } else if (item.kind === "run") {
      for (const action of item.summary.list) map.set(action.id, action);
    }
  }
  return map;
}

/** Last non-empty line of streamed reasoning, used as a compact single-line live preview. */
export function reasoningPreviewLine(text: string): string {
  const lines = text.split("\n");
  for (let index = lines.length - 1; index >= 0; index -= 1) {
    const line = lines[index]?.trim() ?? "";
    if (line.length > 0) return line;
  }
  return "";
}

export interface ConversationLiveSnapshot {
  live: boolean;
  liveLabel: string;
  retryUntil: number | undefined;
  pendingCalls: PendingToolCall[];
}

export function conversationLiveState(view: {
  live: boolean;
  stopping: boolean;
  liveLabel: string;
  thread: { pendingCalls: PendingToolCall[] };
  worker: {
    running: boolean;
    liveLabel: string;
    retryUntil: number;
    pendingCalls: PendingToolCall[];
  };
}): ConversationLiveSnapshot {
  if (view.live) {
    return {
      live: true,
      liveLabel: view.liveLabel,
      retryUntil: undefined,
      pendingCalls: view.thread.pendingCalls,
    };
  }
  if (view.worker.running) {
    return {
      live: true,
      liveLabel: view.stopping ? t("Waiting for the step to finish") : view.worker.liveLabel,
      retryUntil: view.worker.retryUntil || undefined,
      pendingCalls: view.worker.pendingCalls,
    };
  }
  return {
    live: false,
    liveLabel: view.liveLabel,
    retryUntil: undefined,
    pendingCalls: view.thread.pendingCalls,
  };
}

/** Filters internal non-visual bookkeeping items out of the rendered thread. */
export function conversationItems(items: readonly ThreadItem[]): ThreadItem[] {
  return items.filter((item) => item.kind !== "worker");
}
