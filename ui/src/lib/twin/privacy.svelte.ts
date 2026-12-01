import type { TwinPrivacy } from "./pose";

class TwinPrivacyStore {
  #activeNode: HTMLElement | null = null;
  #revealed = $state(false);
  #active = $state(false);

  readonly mode: TwinPrivacy = $derived(!this.#active ? "none" : this.#revealed ? "peek" : "cover");

  enter(node: HTMLElement, revealed: boolean): void {
    this.#activeNode = node;
    this.#revealed = revealed;
    this.#active = true;
  }

  update(node: HTMLElement, revealed: boolean): void {
    if (this.#activeNode !== node) return;
    this.#revealed = revealed;
  }

  leave(node: HTMLElement): void {
    if (this.#activeNode !== node) return;
    this.#activeNode = null;
    this.#active = false;
    this.#revealed = false;
  }
}

export const twinPrivacy = new TwinPrivacyStore();

/** Marks an API key field (or its wrapper with a reveal toggle) so Twin covers its eyes while active. */
export function apiKeyPrivacy(node: HTMLElement, revealed = false) {
  let currentRevealed = revealed;

  const onFocusIn = (): void => {
    twinPrivacy.enter(node, currentRevealed);
  };

  const onFocusOut = (event: FocusEvent): void => {
    if (event.relatedTarget instanceof Node && node.contains(event.relatedTarget)) return;
    twinPrivacy.leave(node);
  };

  node.addEventListener("focusin", onFocusIn);
  node.addEventListener("focusout", onFocusOut);

  return {
    update(nextRevealed = false): void {
      currentRevealed = nextRevealed;
      twinPrivacy.update(node, currentRevealed);
    },
    destroy(): void {
      node.removeEventListener("focusin", onFocusIn);
      node.removeEventListener("focusout", onFocusOut);
      twinPrivacy.leave(node);
    },
  };
}
