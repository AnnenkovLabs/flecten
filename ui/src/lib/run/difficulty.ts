import { type Difficulty, lastDifficulty } from "../../../../shared/difficulty";
import type { AgentEvent } from "../agent-protocol";

/** Each chat keeps its own mode. A new chat always starts in Standard. */
export class ChatDifficulty {
  #chats = new Map<string, Difficulty>();
  #unsent: Difficulty = "standard";

  of(id: string | null): Difficulty {
    return id === null ? this.#unsent : (this.#chats.get(id) ?? "standard");
  }

  choose(id: string | null, value: Difficulty): void {
    if (id === null) this.#unsent = value;
    else this.#chats.set(id, value);
  }

  /** The first message turns the unsent choice into the choice of that chat. */
  focus(id: string | null): void {
    if (id !== null && !this.#chats.has(id)) this.#chats.set(id, this.#unsent);
    this.#unsent = "standard";
  }

  /** A choice made in this window wins over the journal until the window closes. */
  restore(id: string, events: readonly AgentEvent[]): void {
    if (!this.#chats.has(id)) this.#chats.set(id, lastDifficulty(events));
  }

  reset(): void {
    this.#chats.clear();
    this.#unsent = "standard";
  }
}
