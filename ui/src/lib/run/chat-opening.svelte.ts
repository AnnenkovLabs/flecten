import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { errorMessage } from "../run-errors";
import { toast } from "../toast.svelte";
import { afterReplay, attachedEvents } from "./attach";
import { loadHistory, loadReplay } from "./history-requests";
import type { MessageHistory } from "./message-history.svelte";
import type { RunModels } from "./model";
import type { SessionEvent, TaskView } from "./view.svelte";

interface OpeningTarget {
  view: TaskView;
  history: MessageHistory;
  models: RunModels;
  /** Empties the view for the chat that was read, just before it is rebuilt. */
  show(): void;
}

/** Reads a stored chat into a view. Its live events wait until the history is in. */
export class ChatOpening {
  id = $state<string | null>(null);
  #ticket = 0;
  #held: { id: string; events: SessionEvent[] } | null = null;

  get pending(): boolean {
    return this.#held !== null;
  }

  cancel(): void {
    this.#ticket += 1;
    this.#held = null;
    this.id = null;
  }

  /** True when the event belongs to the chat being read and has been kept. */
  hold(event: SessionEvent): boolean {
    if (this.#held?.id !== event.sessionId) return false;
    this.#held.events.push(event);
    return true;
  }

  /** `stale`: another read or a cancel took its place. */
  async read(id: string, target: OpeningTarget): Promise<"read" | "failed" | "stale"> {
    const ticket = ++this.#ticket;
    const current = () => ticket === this.#ticket;
    const revision = target.models.revision(id);
    this.#held = { id, events: [] };
    this.id = id;
    try {
      const stored = await loadHistory(id, current);
      if (!current()) return "stale";
      const [replay, status] = await Promise.all([
        loadReplay(id, current).catch(() => undefined),
        requestAgent({ type: "status", sessionId: id }),
      ]);
      if (!current()) return "stale";
      const buffered = this.#held?.id === id ? this.#held.events : [];
      this.#held = null;
      const events = attachedEvents(stored.events ?? [], replay);
      target.models.restore(id, [...events, ...buffered], status.info, revision);
      target.show();
      target.history.set(stored.messageVersions);
      target.view.restore(events);
      target.view.attach(status.state);
      for (const event of afterReplay(buffered, replay)) target.view.apply(event);
      return "read";
    } catch (error) {
      if (!current()) return "stale";
      this.#held = null;
      toast.error(t("Could not open the task. Select it again. {0}", [errorMessage(error)]));
      return "failed";
    } finally {
      if (current()) this.id = null;
    }
  }
}
