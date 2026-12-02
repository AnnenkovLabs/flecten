const FOCUSABLE_SELECTOR =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

const closingRestorers = new WeakMap<HTMLDialogElement, () => void>();

function focusUnderlyingDialog(exclude?: HTMLDialogElement): boolean {
  const dialogs = Array.from(document.querySelectorAll<HTMLDialogElement>("dialog[open]")).filter(
    (dialog) => dialog !== exclude && dialog.isConnected,
  );
  const top = dialogs.at(-1);
  if (!top) return false;
  const target = top.querySelector<HTMLElement>(FOCUSABLE_SELECTOR) ?? top;
  target.focus({ preventScroll: true });
  return true;
}

export function restoreModalFocus(opener: Element | null, exclude?: HTMLDialogElement): void {
  queueMicrotask(() => {
    const active = document.activeElement;
    if (
      active &&
      active !== document.body &&
      active !== document.documentElement &&
      active !== exclude
    ) {
      return;
    }
    if (opener instanceof HTMLElement && opener.isConnected) {
      opener.focus({ preventScroll: true });
      return;
    }
    focusUnderlyingDialog(exclude);
  });
}

/** Called when an exit transition closes a dialog before Svelte destroys its action. */
export function notifyModalClosing(node: HTMLDialogElement): void {
  const restore = closingRestorers.get(node);
  if (restore) restore();
  else restoreModalFocus(null, node);
}

/** Native dialogs own focus trapping and restoration; every surface shares their lifecycle. */
export function modal(
  node: HTMLDialogElement,
  initialFocus?: () => HTMLElement | null | undefined,
): { destroy: () => void } {
  const opener = document.activeElement;
  let restored = false;

  function restoreOnce(): void {
    if (restored) return;
    restored = true;
    restoreModalFocus(opener, node);
  }

  function focusOnOpen(event: ToggleEvent): void {
    if (event.newState === "open") {
      restored = false;
      if (!initialFocus) return;
      queueMicrotask(() => {
        if (node.open) initialFocus?.()?.focus({ preventScroll: true });
      });
    } else if (event.newState === "closed") {
      restoreOnce();
    }
  }

  closingRestorers.set(node, restoreOnce);
  node.addEventListener("beforetoggle", focusOnOpen);
  node.addEventListener("close", restoreOnce);
  if (!node.open) node.showModal();
  return {
    destroy: () => {
      closingRestorers.delete(node);
      node.removeEventListener("beforetoggle", focusOnOpen);
      node.removeEventListener("close", restoreOnce);
      if (node.open) node.close();
      // Svelte can detach the dialog before cleanup, so native restoration alone is insufficient.
      restoreOnce();
    },
  };
}
