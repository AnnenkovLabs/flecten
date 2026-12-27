import { reducedMotion } from "../../media.svelte";
import { light } from "./light";
import { clock, type Spring, spring, step } from "./motion";
import { type Live, paintString, type StringShape } from "./string-paint";

/** What a chat does to the string: it trembles, swells, shines or lies still. */
export type RowSign = "work" | "need" | "fresh" | "rest";

interface Row {
  need: Spring;
  wave: Spring;
  glow: Spring;
}

export const SIDEBAR_WIDTH = { min: 240, max: 380, default: 288, shut: 9 } as const;
/** Room to the right of the sidebar for the swell. */
const REACH = 80;

/** The border between the sidebar and the chat. Its shape is the state of the chats. */
export class StringEdge {
  readonly width = spring(SIDEBAR_WIDTH.default);
  readonly fold = spring(0);
  readonly pull = { y: 0, a: spring(0) };
  #dip = spring(0);
  #top = 0;
  #bottom = 0;
  #rows = new Map<HTMLElement, Row>();
  #open: HTMLElement | null = null;
  /** What the open row scrolls in. */
  #frameOf: HTMLElement | null = null;
  #canvas: HTMLCanvasElement | undefined;
  #list: HTMLElement | undefined;
  #group: { rows: HTMLElement; head: HTMLElement } | undefined;

  /** Attachment for the canvas the string is drawn on. */
  canvas = (node: HTMLCanvasElement): (() => void) => {
    this.#canvas = node;
    const observer = new ResizeObserver(clock.wake);
    observer.observe(document.documentElement);
    clock.add(this.#frame);
    return () => {
      observer.disconnect();
      clock.remove(this.#frame);
      this.#canvas = undefined;
      document.documentElement.style.removeProperty("--string-w");
    };
  };

  /** Attachment for the scrolling list of chats. */
  list = (node: HTMLElement): (() => void) => {
    this.#list = node;
    // The files and the pages scroll inside the list, and a scroll does not bubble.
    node.addEventListener("scroll", clock.wake, { passive: true, capture: true });
    return () => {
      node.removeEventListener("scroll", clock.wake, { capture: true });
      if (this.#list === node) this.#list = undefined;
    };
  };

  /** Attachment for the group of working chats, whose first child is its header. */
  group = (node: HTMLElement): (() => void) => {
    const [head, rows] = node.children;
    if (head instanceof HTMLElement && rows instanceof HTMLElement) this.#group = { head, rows };
    rows?.addEventListener("scroll", clock.wake, { passive: true });
    return () => {
      rows?.removeEventListener("scroll", clock.wake);
      this.#group = undefined;
    };
  };

  /** Attachment for a scroller that only carries the pocket. */
  wake = (node: HTMLElement): (() => void) => {
    node.addEventListener("scroll", clock.wake, { passive: true });
    return () => node.removeEventListener("scroll", clock.wake);
  };

  /** Attachment for one chat row. */
  row = (sign: RowSign) => (node: HTMLElement) => {
    let row = this.#rows.get(node);
    if (!row) {
      row = { need: spring(0), wave: spring(0), glow: spring(0) };
      this.#rows.set(node, row);
    }
    row.need.to = Number(sign === "need");
    row.wave.to = Number(sign === "work");
    row.glow.to = Number(sign === "fresh");
    clock.wake();
    // The same row with another sign attaches again at once and keeps its springs.
    return () => queueMicrotask(() => !node.isConnected && this.#rows.delete(node));
  };

  /** The pocket is where the open row is; it never travels between rows. `frame` is what the row scrolls in. */
  hold(node: HTMLElement | null, frame: HTMLElement | null): void {
    this.#frameOf = frame;
    if (node === this.#open) return;
    if (node) this.#dip.v = Math.max(this.#dip.v, 0.7);
    this.#open = node;
    clock.wake();
  }

  #aim(origin: number): void {
    const node = this.#open;
    this.#dip.to = 0;
    if (!node?.isConnected) {
      this.#open = null;
      return;
    }
    if (!node.offsetParent) return;
    const box = node.getBoundingClientRect();
    const area = this.#frameOf?.getBoundingClientRect();
    this.#top = box.top - origin;
    this.#bottom = box.bottom - origin;
    if (!area || (box.bottom > area.top && box.top < area.bottom)) this.#dip.to = 1;
  }

  /** Live chats with their place on the string. */
  #live(origin: number): Live[] {
    const area = this.#list?.getBoundingClientRect();
    const group = this.#group;
    const own = group ? [...group.rows.querySelectorAll<HTMLElement>(".task")] : [];
    const head = group?.head.getBoundingClientRect();
    const box = group?.rows.getBoundingClientRect();
    const live: Live[] = [];
    for (const [node, row] of this.#rows) {
      if (!node.offsetParent || (!row.need.v && !row.wave.v && !row.glow.v)) continue;
      const bounds = node.getBoundingClientRect();
      const index = own.indexOf(node);
      const folded = index < 0 ? 0 : this.fold.v;
      let y = bounds.top + bounds.height / 2;
      if (index >= 0 && head && box) {
        if (folded < 0.5 && (y < box.top - 8 || y > box.bottom + 8)) continue;
        // A folded group gathers the trembles of its chats at the header, each still its own.
        const gap = Math.min(16, 44 / own.length);
        const gathered = head.top + head.height / 2 + (index - (own.length - 1) / 2) * gap;
        y += (gathered - y) * folded;
      } else if (area && (y < area.top - 10 || y > area.bottom + 10)) continue;
      live.push({
        y: y - origin,
        tight: 1 - 0.5 * folded,
        need: row.need.v,
        wave: row.wave.v,
        glow: row.glow.v,
      });
    }
    return live;
  }

  #frame = (dt: number, seconds: number): boolean => {
    const canvas = this.#canvas;
    if (!canvas) return false;
    let busy = step(this.width, dt, 190, 25);
    busy = step(this.#dip, dt, 3600, 120) || busy;
    busy = step(this.pull.a, dt, 420, 13) || busy;
    busy = step(this.fold, dt, 170, 24) || busy;
    let working = false;
    for (const row of this.#rows.values()) {
      busy = step(row.need, dt, 260, 11) || busy;
      busy = step(row.wave, dt, 60, 13) || busy;
      busy = step(row.glow, dt, 60, 14) || busy;
      working ||= row.wave.to > 0;
    }
    light.working = working;
    document.documentElement.style.setProperty("--string-w", `${this.width.v.toFixed(2)}px`);

    const origin = canvas.getBoundingClientRect().top;
    this.#aim(origin);
    const open = this.#open && this.#rows.get(this.#open);
    const list = (this.#frameOf ?? this.#list)?.getBoundingClientRect();
    const shape: StringShape = {
      height: window.innerHeight,
      edge: this.width.v,
      reach: Math.max(this.width.v, SIDEBAR_WIDTH.default) + REACH,
      top: this.#top,
      bottom: this.#bottom,
      ceiling: (list?.top ?? 0) - origin,
      dip: this.#dip.v,
      pull: { y: this.pull.y - origin, by: this.pull.a.v },
      ripple: open ? open.wave.v : this.#open === this.#group?.head ? this.fold.v : 0,
      live: this.#live(origin),
      seconds: reducedMotion.current ? 0 : seconds,
    };
    paintString(canvas, shape, light.accent);
    return !reducedMotion.current && (busy || working || this.#dip.v !== this.#dip.to);
  };
}
