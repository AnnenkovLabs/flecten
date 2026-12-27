import { tick } from "svelte";
import {
  indexOfKey,
  itemKind,
  lineStart,
  readableAt,
  readPosition,
  saveReadPosition,
} from "./new-line";
import type { ThreadItem } from "./types";

/** One chat view's line: worked out at opening and on return, then left where it is. */
export class NewLine {
  /** Id of the item the line stands above. */
  at = $state<string>();
  #chat = "";
  #opened = false;
  #own = 0;
  #news = 0;
  #unread = 0;
  #read: { key: string; index: number } | undefined;

  #place(items: readonly ThreadItem[], unread: number | undefined): boolean {
    const index = lineStart(items, readPosition(this.#chat), unread);
    this.at = index === undefined ? undefined : items[index]?.id;
    return this.at !== undefined;
  }

  /**
   * Call whenever the chat or its items change. `watching`: the person is at the end with the
   * window focused. Returns true when the chat has just been opened with a line.
   */
  update(chat: string, items: readonly ThreadItem[], watching: boolean, unread?: number): boolean {
    if (chat !== this.#chat) {
      this.#chat = chat;
      this.#opened = false;
      this.at = undefined;
      this.#read = undefined;
    }
    if (!items.length) return false;
    let own = 0;
    let news = 0;
    for (const item of items) {
      const kind = itemKind(item);
      if (kind === "own") own += 1;
      else if (kind === "news") news += 1;
    }
    const sent = own > this.#own;
    // A line's count can arrive after its message.
    const arrived = news > this.#news || (unread ?? 0) > this.#unread;
    this.#own = own;
    this.#news = news;
    this.#unread = unread ?? 0;
    if (!this.#opened) {
      this.#opened = true;
      const placed = this.#place(items, unread);
      if (readPosition(chat) === null) {
        // Remember that the chat was opened: what comes later can be new.
        const before = placed
          ? items.findIndex((item) => item.id === this.at) - 1
          : items.length - 1;
        saveReadPosition(chat, readableAt(items, before)?.key ?? "");
      }
      return placed;
    }
    if (sent) this.at = undefined;
    else if (!this.at && arrived && !watching) this.#place(items, unread);
    return false;
  }

  /** The window or the chat came back on screen. */
  refocus(items: readonly ThreadItem[], unread?: number): void {
    if (this.#opened && !this.at && items.length) this.#place(items, unread);
  }

  /**
   * The end of the item at `seen` is in view. Saves the position and returns the index of the
   * furthest item read, so a line can tell the server what is left.
   */
  read(items: readonly ThreadItem[], seen: number): number | undefined {
    if (!this.#opened) return;
    const found = readableAt(items, seen);
    if (!found) return;
    if (this.#read?.key !== found.key) {
      const saved = readPosition(this.#chat);
      const known = this.#read && saved === this.#read.key ? this.#read.index : undefined;
      // Reading only moves forward; a position from another branch is replaced.
      const index = known ?? (saved ? indexOfKey(items, saved) : -1);
      if (found.index > index) {
        saveReadPosition(this.#chat, found.key);
        this.#read = found;
      } else {
        this.#read = saved ? { key: saved, index } : undefined;
      }
    }
    return this.#read?.index;
  }
}

/** The last row whose end is above the bottom edge: rows are ordered, so halve. */
function lastEnded(scroller: HTMLElement, selector: string): HTMLElement | undefined {
  const rows = scroller.querySelectorAll<HTMLElement>(selector);
  const limit = scroller.getBoundingClientRect().bottom + 1;
  let low = 0;
  let high = rows.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((rows[middle] as HTMLElement).getBoundingClientRect().bottom <= limit) low = middle + 1;
    else high = middle;
  }
  return rows[low - 1];
}

/**
 * Reports what the person has in front of them: only with the window focused and the chat on
 * screen. `returned` runs first when either comes back.
 */
export function watchReading(
  scroller: HTMLElement,
  selector: string,
  returned: () => void,
  seen: (row: HTMLElement) => void,
): { check(): void; destroy(): void } {
  let frame = 0;
  let hidden = scroller.clientHeight === 0;
  const check = () => {
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      if (!document.hasFocus() || !scroller.checkVisibility() || !scroller.clientHeight) return;
      const row = lastEnded(scroller, selector);
      if (row) seen(row);
    });
  };
  const back = () => {
    if (document.visibilityState !== "visible" || !document.hasFocus()) return;
    returned();
    check();
  };
  const observer = new ResizeObserver(() => {
    if (hidden && scroller.clientHeight) back();
    hidden = scroller.clientHeight === 0;
    check();
  });
  observer.observe(scroller);
  if (scroller.firstElementChild) observer.observe(scroller.firstElementChild);
  scroller.addEventListener("scroll", check, { passive: true });
  window.addEventListener("focus", back);
  document.addEventListener("visibilitychange", back);
  return {
    check,
    destroy() {
      cancelAnimationFrame(frame);
      observer.disconnect();
      scroller.removeEventListener("scroll", check);
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    },
  };
}

/**
 * Opens a chat that has a line: at the end as usual when the unread part fits, otherwise with the
 * line near the top. `reveal` mounts the line's row and stops following the end.
 */
export async function openAtLine(view: {
  scroller: HTMLElement;
  row(): Element | null | undefined;
  stale(): boolean;
  toEnd(): void;
  reveal(): void;
  moved(): void;
}): Promise<void> {
  await tick(); // The saved position is restored first; the line then replaces it.
  view.toEnd();
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  if (view.stale() || !lineAbove(view.scroller, view.row())) return;
  view.reveal();
  await tick();
  holdLine(view.scroller, view.row, view.moved);
}

/** True when the line's row starts above the top edge, so the unread part does not fit. */
function lineAbove(scroller: HTMLElement, row: Element | null | undefined): boolean {
  return !row || row.getBoundingClientRect().top < scroller.getBoundingClientRect().top - 1;
}

/**
 * Keeps the line at a quarter of the height while rows load and are measured, until the person
 * does something: the button that jumps to the end stands outside the scroller.
 */
function holdLine(
  scroller: HTMLElement,
  row: () => Element | null | undefined,
  moved: () => void,
): void {
  const events = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
  let frames = 0;
  const stop = () => {
    frames = Number.POSITIVE_INFINITY;
    for (const name of events) document.removeEventListener(name, stop, true);
  };
  for (const name of events)
    document.addEventListener(name, stop, { passive: true, capture: true });
  const step = () => {
    if (!Number.isFinite(frames) || !scroller.isConnected) return;
    const target = row();
    if (target) {
      const delta =
        target.getBoundingClientRect().top -
        scroller.getBoundingClientRect().top -
        scroller.clientHeight / 4;
      if (Math.abs(delta) >= 1) {
        scroller.scrollTop += delta;
        moved();
      }
    }
    frames += 1;
    if (frames < 20) requestAnimationFrame(step);
    else stop();
  };
  step();
}
