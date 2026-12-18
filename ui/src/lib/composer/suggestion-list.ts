import { tick } from "svelte";
import { visibleViewport } from "../popover";

interface SuggestionListOptions {
  count: number;
  active: number;
  onMove: (index: number) => void;
  onSelect: (index: number) => void;
  onClose: () => void;
}

/** Menus remain inside their composer, including in split view. Never scroll
 * the new-task screen itself to reach a suggestion. */
function fitSuggestions(node: HTMLElement, anchor: HTMLElement) {
  const hero = anchor.closest<HTMLElement>(".ns");
  function place() {
    if (node.inert) return;
    const bounds = anchor.getBoundingClientRect();
    const clip = hero?.getBoundingClientRect();
    const viewport = visibleViewport();
    const above = bounds.top - Math.max(clip?.top ?? 0, viewport.top) - 16;
    const below =
      Math.min(clip?.bottom ?? Infinity, viewport.top + viewport.height) - bounds.bottom - 16;
    // Prefer the side opposite the conversation or greeting when at least a
    // group heading and two full rows fit; otherwise take the larger side.
    const down = hero ? below >= 144 || below >= above : above < 144 && below > above;
    node.dataset.side = down ? "below" : "above";
    node.style.setProperty(
      "--suggestion-room",
      `${Math.max(0, Math.floor(down ? below : above))}px`,
    );
  }

  place();
  const observer = new ResizeObserver(place);
  observer.observe(anchor);
  if (hero) {
    observer.observe(hero);
    const frame = anchor.closest(".ns-frame");
    if (frame) observer.observe(frame);
    hero.addEventListener("scroll", place);
  }
  window.addEventListener("resize", place);
  window.visualViewport?.addEventListener("resize", place);
  return () => {
    observer.disconnect();
    hero?.removeEventListener("scroll", place);
    window.removeEventListener("resize", place);
    window.visualViewport?.removeEventListener("resize", place);
  };
}

/** Keep focus in this prompt while navigating either command or context suggestions. */
export function suggestionList(node: HTMLElement, initial: SuggestionListOptions) {
  const host = node.parentElement;
  const root = node.ownerDocument;
  const prompt = host?.querySelector<HTMLElement>(".prompt-editor");
  const release = host?.classList.contains("composer") ? fitSuggestions(node, host) : undefined;
  let options = initial;

  function sync(reveal: boolean) {
    if (node.inert || !node.isConnected) return;
    const row = node.querySelector<HTMLElement>('[aria-selected="true"]');
    if (row) prompt?.setAttribute("aria-activedescendant", row.id);
    else prompt?.removeAttribute("aria-activedescendant");
    if (!reveal || !row) return;
    // The sticky label sits inside the theme's list padding, not at y=0.
    // Compare live edges so fractional font sizes and zoom don't cover a row.
    const bounds = node.getBoundingClientRect();
    const item = row.getBoundingClientRect();
    const top = node.querySelector(".lh-menu-group")?.getBoundingClientRect().bottom ?? bounds.top;
    if (options.active === 0) node.scrollTop = 0;
    else if (item.top < top) node.scrollTop -= Math.ceil(top - item.top);
    else if (item.bottom > bounds.bottom) node.scrollTop += Math.ceil(item.bottom - bounds.bottom);
  }

  function keydown(event: KeyboardEvent): void {
    if (
      node.inert ||
      event.isComposing ||
      event.keyCode === 229 ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    if (!(event.target instanceof Node) || !prompt?.contains(event.target)) return;
    const { active, count, onMove, onSelect, onClose } = options;
    if (event.key === "Tab") {
      onClose();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      event.stopPropagation();
      if (count === 0) return;
      onMove(Math.max(0, Math.min(active + (event.key === "ArrowDown" ? 1 : -1), count - 1)));
      void tick().then(() => sync(true));
    } else if (event.key === "Enter" && !event.shiftKey && count > 0) {
      event.preventDefault();
      event.stopPropagation();
      onSelect(active);
    }
  }

  function dismiss(event: Event) {
    if (node.inert || !(event.target instanceof Node)) return;
    if (!prompt?.contains(event.target) && !node.contains(event.target)) options.onClose();
  }

  void tick().then(() => sync(true));
  host?.addEventListener("keydown", keydown, true);
  root.addEventListener("pointerdown", dismiss, true);
  root.addEventListener("focusin", dismiss, true);
  return {
    update(next: SuggestionListOptions) {
      const changed = options.count !== next.count || (next.active === 0 && options.active !== 0);
      options = next;
      void tick().then(() => sync(changed));
    },
    destroy() {
      release?.();
      if (prompt?.getAttribute("aria-controls") === node.id) {
        prompt.removeAttribute("aria-activedescendant");
      }
      host?.removeEventListener("keydown", keydown, true);
      root.removeEventListener("pointerdown", dismiss, true);
      root.removeEventListener("focusin", dismiss, true);
    },
  };
}
