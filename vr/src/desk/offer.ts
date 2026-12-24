import type { RoundResult } from "../contracts";

const KINDS: ReadonlyArray<RoundResult["kind"]> = ["blades", "toss", "squats"];
/** A round is offered only for work that has already taken this long. */
const WAIT = 20;
const SHOWN = 20;
/** The button comes with every longer work, the spoken words only now and then. */
const QUIET = 600;

export interface Offer {
  readonly kind: RoundResult["kind"];
  /** Once a frame: is the agent working, and is the person free to play? */
  update(dt: number, working: boolean, free: boolean): void;
  /** The person started a round, with this offer or without it. */
  played(): void;
}

/** Decides when the teammate offers a round: once per piece of work, a different round each time. */
export function createOffer(show: (on: boolean) => void, say: () => void): Offer {
  let turn = 0;
  let worked = 0;
  let quiet = 0;
  let shown = false;
  let done = false;
  const set = (on: boolean): void => {
    if (on === shown) return;
    shown = on;
    show(on);
  };
  return {
    get kind() {
      return KINDS[turn % KINDS.length] as RoundResult["kind"];
    },
    update(dt, working, free) {
      quiet = Math.max(0, quiet - dt);
      if (!working) {
        if (shown) turn++;
        worked = 0;
        done = false;
        set(false);
        return;
      }
      if (done) return;
      if (free) worked += dt;
      if (worked >= WAIT + SHOWN) {
        done = true;
        turn++;
      }
      set(free && !done && worked >= WAIT);
      if (!shown || quiet > 0) return;
      quiet = QUIET;
      say();
    },
    played() {
      if (!done) turn++;
      done = true;
      set(false);
    },
  };
}
