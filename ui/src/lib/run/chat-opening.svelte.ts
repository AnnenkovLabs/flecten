import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { errorMessage } from "../run-errors";
import { toast } from "../toast.svelte";
import { afterReplay } from "./attach";
import { loadChat } from "./history-requests";
import type { MessageHistory } from "./message-history.svelte";
import type { RunModels } from "./model";
import type { SessionEvent, TaskView } from "./view.svelte";

interface OpeningTarget {
  view: TaskView;
  history: MessageHistory;
  models: RunModels;
  /** Empties the view for the chat that was read, just before it is rebuilt. */
  show(): void;
  /** The view still holds this chat; another one may have taken it since. */
  shown(): boolean;
  /** The history can be read; the core still wakes the session behind it. */
  ready?(): void;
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
      const chat = await loadChat(id, current);
      if (!current()) return "stale";
      const buffered = this.#held?.events ?? [];
      this.#held = null;
      target.models.restore(id, [...chat.events, ...buffered], undefined, revision);
      const shownRevision = target.models.revision(id);
      target.show();
      target.history.set(chat.messageVersions);
      target.view.restore(chat.events);
      for (const event of afterReplay(buffered, chat.replay)) target.view.apply(event);
      this.id = null;
      target.ready?.();
      const status = await requestAgent({ type: "status", sessionId: id });
      if (!target.shown()) return "stale";
      target.models.restore(id, [], status.info, shownRevision);
      target.view.attach(status.state);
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
