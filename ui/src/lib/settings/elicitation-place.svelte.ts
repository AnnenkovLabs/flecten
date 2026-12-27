import type { Attachment } from "svelte/attachments";
import { elicitationDefaults, elicitationFields } from "./elicitation";
import type { ElicitationRequest, ElicitationValue } from "./extension-types";

type Values = Record<string, ElicitationValue>;

/** Where a server's request stands now: in an open chat or, when none is on screen, above the window. */
class ElicitationPlace {
  #docks = $state(0);
  #draft = $state<{ id: string; values: Values }>();

  /** True while a chat with the card is on screen. */
  get docked(): boolean {
    return this.#docks > 0;
  }

  readonly dock: Attachment = (node) => {
    let seen = false;
    const set = (next: boolean): void => {
      if (next !== seen) this.#docks += next ? 1 : -1;
      seen = next;
    };
    const observer = new IntersectionObserver((entries) =>
      set(entries.at(-1)?.isIntersecting ?? false),
    );
    observer.observe(node);
    return () => {
      observer.disconnect();
      set(false);
    };
  };

  /** What is typed so far follows the card from the chat to the window and back. */
  draft(request: ElicitationRequest): Values {
    if (this.#draft?.id !== request.id)
      this.#draft = { id: request.id, values: elicitationDefaults(elicitationFields(request)) };
    return this.#draft.values;
  }
}

export const elicitationPlace = new ElicitationPlace();
