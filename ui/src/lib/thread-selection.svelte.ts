import { tick } from "svelte";
import { matchesShortcutKey } from "./thread-shortcuts";

/** A boundary inside a row, kept as text length too so a re-rendered row can take it back. */
interface End {
  row: string;
  node: Node;
  offset: number;
  chars: number;
}

export function rowElement(content: Element, id: string): HTMLElement | null {
  return content.querySelector<HTMLElement>(`:scope > [data-row="${CSS.escape(id)}"]`);
}

function endOf(content: Element, node: Node | null, offset: number): End | undefined {
  const element = node instanceof Element ? node : node?.parentElement;
  const slot = element?.closest<HTMLElement>("[data-row]");
  if (!node || !slot?.dataset.row || slot.parentElement !== content) return;
  const before = document.createRange();
  before.setStart(slot, 0);
  before.setEnd(node, offset);
  return { row: slot.dataset.row, node, offset, chars: before.toString().length };
}

function pointAt(slot: HTMLElement, chars: number): [Node, number] {
  const walker = document.createTreeWalker(slot, NodeFilter.SHOW_TEXT);
  let left = chars;
  let last: Text | undefined;
  for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
    if (left <= node.data.length) return [node, left];
    left -= node.data.length;
    last = node;
  }
  return last ? [last, last.data.length] : [slot, 0];
}

/** Follows the native selection over a virtualized thread and names the rows it must keep. */
export class ThreadSelection {
  /** Item ids of the rows holding the anchor and the focus. */
  pins = $state.raw<readonly string[]>([]);
  #anchor: End | undefined;
  #focus: End | undefined;
  #extending = false;
  #content: HTMLElement | undefined;
  #ids: () => readonly string[] = () => [];

  sync = (): void => {
    const content = this.#content;
    const selection = document.getSelection();
    if (!content || !selection || this.#extending) return;
    const inside = (node: Node | null) => Boolean(node && content.contains(node));
    const { anchorNode, focusNode } = selection;
    if (!inside(anchorNode) && !inside(focusNode)) {
      this.#anchor = this.#focus = undefined;
    } else {
      // An end over a spacer or outside the rows keeps the row it had.
      this.#anchor = endOf(content, anchorNode, selection.anchorOffset) ?? this.#anchor;
      this.#focus = endOf(content, focusNode, selection.focusOffset) ?? this.#focus;
    }
    const next = [this.#anchor?.row, this.#focus?.row].filter((row) => row !== undefined);
    if (next.join() !== this.pins.join()) this.pins = next;
  };

  /** A streaming row re-renders its last block: put the ends back at the same characters. */
  #restore(): void {
    const content = this.#content;
    const anchor = this.#anchor;
    const focus = this.#focus;
    if (!content || !anchor || !focus || (anchor.node.isConnected && focus.node.isConnected))
      return;
    const place = (end: End): [Node, number] | undefined => {
      if (end.node.isConnected) return [end.node, end.offset];
      const slot = rowElement(content, end.row);
      return slot ? pointAt(slot, end.chars) : undefined;
    };
    const from = place(anchor);
    const to = place(focus);
    if (from && to) document.getSelection()?.setBaseAndExtent(...from, ...to);
  }

  /** Mounts the row at one end of the thread, then moves the focus (and maybe the anchor) there. */
  async #reach(last: boolean, whole: boolean): Promise<void> {
    const content = this.#content;
    const ids = this.#ids();
    const first = ids[0];
    const target = ids[last ? ids.length - 1 : 0];
    const selection = document.getSelection();
    if (!content || !first || !target || !selection) return;
    this.#extending = true;
    this.pins = whole ? [first, target] : [this.#anchor?.row ?? target, target];
    await tick();
    const end = rowElement(content, target);
    const start = rowElement(content, first);
    if (end && whole && start) {
      selection.setBaseAndExtent(start, 0, end, end.childNodes.length);
    } else if (end && selection.rangeCount > 0) {
      selection.extend(end, last ? end.childNodes.length : 0);
    }
    this.#extending = false;
    this.sync();
  }

  #keydown = (event: KeyboardEvent): void => {
    const target = event.target as Element;
    if (event.defaultPrevented || event.altKey) return;
    if (target.closest("input, textarea, select, [contenteditable='true']")) return;
    const modifier = event.ctrlKey || event.metaKey;
    if (modifier && !event.shiftKey && matchesShortcutKey(event, "a", "KeyA")) {
      event.preventDefault();
      void this.#reach(true, true);
    } else if (modifier && event.shiftKey && (event.key === "Home" || event.key === "End")) {
      event.preventDefault();
      void this.#reach(event.key === "End", false);
    }
  };

  /**
   * Autoscroll takes a dragging pointer over the composer: while the button is down, only the
   * transcript can be selected (thread.css), so the drag never ends outside it.
   */
  #drag = (event: MouseEvent): void => {
    if (event.button !== 0 || !this.#content?.contains(event.target as Node)) return;
    document.documentElement.classList.add("is-selecting-thread");
    window.addEventListener("mouseup", this.#release, { once: true });
    window.addEventListener("blur", this.#release, { once: true });
  };

  #release = (): void => document.documentElement.classList.remove("is-selecting-thread");

  attach(scroller: HTMLElement, content: HTMLElement, ids: () => readonly string[]): () => void {
    this.#content = content;
    this.#ids = ids;
    const observer = new MutationObserver(() => this.#restore());
    observer.observe(content, { childList: true, subtree: true, characterData: true });
    document.addEventListener("selectionchange", this.sync);
    scroller.addEventListener("scroll", this.sync, { capture: true, passive: true });
    scroller.addEventListener("keydown", this.#keydown);
    scroller.addEventListener("mousedown", this.#drag);
    return () => {
      this.#release();
      scroller.removeEventListener("mousedown", this.#drag);
      observer.disconnect();
      document.removeEventListener("selectionchange", this.sync);
      scroller.removeEventListener("scroll", this.sync, { capture: true });
      scroller.removeEventListener("keydown", this.#keydown);
      this.#content = undefined;
    };
  }
}
