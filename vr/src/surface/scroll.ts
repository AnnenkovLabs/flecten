import type { Hand } from "../contracts";

export interface Scroller {
  /** Millimetres scrolled; draw with `scrolled(g, ..., offset, draw)`. */
  offset: number;
  /** Set from the paint: content height minus window height. */
  limit(longest: number): void;
  /** From the press of the area's button: the hand now drags the page. */
  grab(hand: Hand): void;
  release(): void;
  /** Call each frame; true when the page should be redrawn. */
  update(): boolean;
}

export function createScroller(): Scroller {
  let longest = 0;
  let grip: Hand | undefined;
  let last = 0;
  let drawn = 0;
  const scroller: Scroller = {
    offset: 0,
    limit(next) {
      longest = Math.max(0, next);
      scroller.offset = Math.min(scroller.offset, longest);
    },
    grab(hand) {
      grip = hand;
      last = hand.tip.y;
    },
    release() {
      grip = undefined;
    },
    update() {
      if (!grip) return false;
      scroller.offset = Math.min(
        longest,
        Math.max(0, scroller.offset + (grip.tip.y - last) * 1600),
      );
      last = grip.tip.y;
      // Redrawn in steps: a texture upload every frame would cost more than it shows.
      if (Math.abs(scroller.offset - drawn) < 4) return false;
      drawn = scroller.offset;
      return true;
    },
  };
  return scroller;
}
