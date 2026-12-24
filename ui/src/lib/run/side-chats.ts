import { SvelteMap } from "svelte/reactivity";
import type { RunStore } from "../run.svelte";
import { SideChat } from "./side-chat.svelte";
import type { SubagentView } from "./subagents.svelte";

/** The side chats with a tab. Each lives as long as something on screen holds it. */
export class SideChats {
  #chats = new SvelteMap<string, { chat: SideChat; holds: number }>();

  constructor(private readonly run: RunStore) {}

  /** Each call is matched by one `close`: a pane may be rebuilt before the old one is gone. */
  open(id: string): SideChat {
    const entry = this.#chats.get(id) ?? { chat: new SideChat(this.run, id), holds: 0 };
    entry.holds += 1;
    this.#chats.set(id, entry);
    return entry.chat;
  }

  get(id: string): SideChat | undefined {
    return this.#chats.get(id)?.chat;
  }

  close(id: string): void {
    const entry = this.#chats.get(id);
    if (!entry || --entry.holds > 0) return;
    this.#chats.delete(id);
    entry.chat.dispose();
  }

  /** Subagents of the side chats; those of the main chat are its own. */
  get subagents(): SubagentView[] {
    return [...this].flatMap((chat) => chat.view.subagents.items);
  }

  /** The chat, main or side, that a subagent works for. */
  ownerOf(subagent: string): RunStore | SideChat | undefined {
    return [this.run, ...this].find((chat) =>
      chat.view.subagents.items.some((item) => item.id === subagent),
    );
  }

  *[Symbol.iterator](): IterableIterator<SideChat> {
    for (const entry of this.#chats.values()) yield entry.chat;
  }
}
