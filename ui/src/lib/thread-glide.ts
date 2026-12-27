/** How fast the view catches up with the end: 95% of the way in three of these. */
const EASE_MS = 65;
/** A row that only gave way to the next one leaves its place free this long. */
const HOLD_MS = 450;

export function glideStep(top: number, target: number, elapsed: number): number {
  const next = top + (target - top) * (1 - Math.exp(-elapsed / EASE_MS));
  return Math.abs(target - next) < 0.5 ? target : next;
}

/**
 * Keeps the end of a chat in view. Rows come and go while tools run: the view glides after what is
 * added, and what is removed does not pull the text back down before the next row had its chance.
 */
export class EndGlide {
  #frame = 0;
  #top = 0;
  #last = 0;
  #shrunkAt: number | undefined;

  constructor(
    private readonly parts: () => { scroller: HTMLElement; content: HTMLElement },
    private readonly following: () => boolean,
    private readonly moved: (top: number) => void,
  ) {}

  /** `top` is where the view stood before the change: the browser may have clamped it since. */
  follow(top: number): void {
    const { scroller } = this.parts();
    if (!this.#frame) {
      this.#top = Math.max(top, scroller.scrollTop);
      this.#last = performance.now();
      this.#shrunkAt = undefined;
    }
    const target = this.#target();
    const far = Math.abs(target - this.#top) > scroller.clientHeight;
    if (far || document.hidden || matchMedia("(prefers-reduced-motion: reduce)").matches)
      return void this.jump(target);
    this.#place(this.#top, target);
    if (!this.#frame && this.#top !== target) this.#frame = requestAnimationFrame(this.#tick);
  }

  jump(top: number): void {
    this.stop();
    this.#place(top, top);
  }

  stop(): void {
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
    // The chat may be gone already.
    this.parts().content?.style.removeProperty("min-height");
  }

  #tick = (now: number): void => {
    this.#frame = 0;
    if (!this.following()) {
      this.stop();
      return;
    }
    const elapsed = Math.max(0, now - this.#last);
    this.#last = now;
    const target = this.#target();
    if (target >= this.#top) this.#shrunkAt = undefined;
    else this.#shrunkAt ??= now;
    if (this.#shrunkAt === undefined || now - this.#shrunkAt > HOLD_MS)
      this.#place(glideStep(this.#top, target, elapsed), target);
    if (this.#top !== target) this.#frame = requestAnimationFrame(this.#tick);
  };

  /** Where the view would end without the room held for a row that left. */
  #target(): number {
    const { scroller, content } = this.parts();
    const held = content.style.minHeight;
    content.style.minHeight = "";
    const target = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
    content.style.minHeight = held;
    return target;
  }

  #place(top: number, target: number): void {
    const { scroller, content } = this.parts();
    this.#top = top;
    content.style.minHeight = top > target ? `${top + scroller.clientHeight}px` : "";
    scroller.scrollTop = top;
    this.moved(scroller.scrollTop);
  }
}
