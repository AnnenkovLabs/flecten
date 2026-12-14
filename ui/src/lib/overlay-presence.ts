import { notifyModalClosing } from "./modal";
import { prefersReducedMotion } from "./motion";

/** Keep native and inline surfaces mounted only for their visual exit. Svelte
 * marks the outgoing element inert immediately, including on rapid reversals. */
export function overlayPresence(node: HTMLElement) {
  return (options?: { direction: "in" | "out" }) => {
    if (options?.direction !== "out") {
      if (node instanceof HTMLDialogElement) {
        if (!node.open) node.showModal();
      } else if (node.popover !== null && !node.matches(":popover-open")) {
        node.showPopover();
      }
      return { duration: 0 };
    }

    if (node instanceof HTMLDialogElement) {
      if (node.open) node.close();
      notifyModalClosing(node);
    } else if (node.matches(":popover-open")) {
      node.hidePopover();
    }
    return {
      duration: prefersReducedMotion()
        ? 0
        : Number(getComputedStyle(node).getPropertyValue("--overlay-exit-ms")),
    };
  };
}
