import { getContext, setContext } from "svelte";
import type { AgentSessionSummary } from "./types";

/** What a thread needs to name and open another chat of the project. */
export interface ChatLinks {
  title(id: string): string | undefined;
  open(id: string): void;
}

const key = Symbol("chats");

export function provideChats(
  run: { readonly sessions: readonly AgentSessionSummary[] },
  open: (id: string) => void,
): void {
  setContext<ChatLinks>(key, {
    title: (id) => run.sessions.find((session) => session.id === id)?.title,
    open,
  });
}

export function chatLinks(): ChatLinks | undefined {
  return getContext<ChatLinks | undefined>(key);
}
