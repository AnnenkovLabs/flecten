// The words selected inside a waiting plan, and where to put the button that comments on them.

export interface PlanSelection {
  quote: string;
  block: number;
  top: number;
  left: number;
}

const blockUnder = (node: Node | null): HTMLElement | null | undefined =>
  (node instanceof Element ? node : node?.parentElement)?.closest<HTMLElement>("[data-block]");

export function planSelection(node: HTMLElement, report: (found?: PlanSelection) => void) {
  function read(): void {
    const selection = document.getSelection();
    const quote = selection?.toString().trim() ?? "";
    const from = blockUnder(selection?.anchorNode ?? null);
    const to = blockUnder(selection?.focusNode ?? null);
    if (!selection || !quote || !from || !to || !node.contains(from) || !node.contains(to)) {
      report();
      return;
    }
    const range = selection.getRangeAt(0).getBoundingClientRect();
    const frame = node.getBoundingClientRect();
    // Below the selection: a phone puts its own menu above it.
    report({
      quote: quote.slice(0, 2_000),
      block: Math.max(Number(from.dataset.block), Number(to.dataset.block)),
      top: range.bottom - frame.top + 6,
      left: Math.max(8, Math.min(range.left - frame.left, frame.width - 140)),
    });
  }
  document.addEventListener("selectionchange", read);
  return { destroy: () => document.removeEventListener("selectionchange", read) };
}
