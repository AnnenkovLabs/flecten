import { getContext, setContext } from "svelte";

/** What tells a side chat apart from the main one, which has no scope. */
export interface ChatScope {
  readonly id: string;
  /** Key of its unsent message. */
  readonly draft: string;
}

const chatKey = Symbol("chat");

export function provideChat(chat: ChatScope): void {
  setContext(chatKey, chat);
}

export function useChat(): ChatScope | undefined {
  return getContext<ChatScope | undefined>(chatKey);
}

/** The side chat holding a node, marked by `data-side-chat`. */
export function chatAt(node: Node | EventTarget | null | undefined): string | undefined {
  if (!node) return undefined;
  const element = "closest" in node ? (node as Element) : (node as Node).parentElement;
  return element?.closest<HTMLElement>("[data-side-chat]")?.dataset.sideChat;
}
