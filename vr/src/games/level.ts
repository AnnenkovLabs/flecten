// How hard it cuts: up after a phrase cut nearly whole, down after a poor one, remembered for next time.
import type { Level } from "./chart";

const KEY = "flecten.vr.blades.level";
/** Fewer than this in a phrase say nothing about the person. */
const ENOUGH = 6;

export interface Form {
  /** The level for the next phrase, from how the last one went. */
  next(): Level;
  judge(good: boolean): void;
  /** `easy`: seated or gentle, always from the bottom. */
  reset(easy: boolean): void;
}

export function createForm(): Form {
  let level: Level = 1;
  let good = 0;
  let asked = 0;
  return {
    next() {
      if (asked >= ENOUGH) {
        const share = good / asked;
        if (share >= 0.9 && level < 2) level++;
        else if (share < 0.7 && level > 0) level--;
        good = asked = 0;
        try {
          localStorage.setItem(KEY, String(level));
        } catch {}
      }
      return level;
    },
    judge(well) {
      asked++;
      if (well) good++;
    },
    reset(easy) {
      good = asked = 0;
      let stored: string | null = null;
      try {
        stored = localStorage.getItem(KEY);
      } catch {}
      level = easy ? 0 : stored === "0" ? 0 : stored === "2" ? 2 : 1;
    },
  };
}
