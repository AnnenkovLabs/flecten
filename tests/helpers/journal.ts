import type { AgentReplay } from "../../ui/src/lib/run/attach";
import type { AgentEvent } from "../../ui/src/lib/types";

/** What the core adds to the events of a chat on their way to a window: order, time and replay. */
export class Journal {
  readonly #events: AgentEvent[] = [];

  stamp<T extends AgentEvent>(event: T): T {
    const stamped = { ...event, seq: this.#events.length + 1, timestamp: Date.now() };
    this.#events.push(stamped);
    return stamped;
  }

  replay(sessionId: string): AgentReplay {
    const events = [...this.#events];
    return { sessionId, events, seq: events.length, running: true };
  }
}
