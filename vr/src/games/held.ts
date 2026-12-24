// What the drawn swords give way to: each other and the ground. The real poses stay as the hands are.
import { Quaternion, type Vector3 } from "three";
import type { Sword } from "./blade";
import { type Clash, createPair, LIMIT } from "./clash";
import { createStop, type Resting } from "./ground";

/** Radians a second at which a drawn edge comes back once it is free: the limit in a tenth of a second. */
const BACK = LIMIT / 0.1;
const STILL = new Quaternion();

export interface Held {
  clash: Clash;
  resting: [Resting, Resting];
  /** Sets `shown` of both swords from their real poses; `origin` is where the arena stands. */
  update(list: [Sword, Sword], dt: number, origin: Vector3): void;
}

/** A contact takes hold at once; a free edge comes back calmly. */
function follow(turn: Quaternion, goal: Quaternion, touching: boolean, dt: number): void {
  if (touching) turn.copy(goal);
  else turn.rotateTowards(STILL, BACK * dt);
}

export function createHeld(): Held {
  const pair = createPair();
  const stops = [createStop(), createStop()] as const;
  /** What each drawn edge has given: to the other edge, and to the ground. */
  const given = [0, 1].map(() => ({ pair: new Quaternion(), ground: new Quaternion() }));
  return {
    clash: pair.state,
    resting: [stops[0].state, stops[1].state],
    update(list, dt, origin) {
      pair.update(list[0], list[1], dt);
      for (let s = 0; s < 2; s++) {
        const { pair: aside, ground } = given[s]!;
        const stop = stops[s]!;
        follow(aside, pair.turns[s]!, pair.state.touching, dt);
        stop.update(list[s]!, aside, origin, dt);
        follow(ground, stop.turn, stop.state.touching, dt);
        list[s]!.shown.copy(ground).multiply(aside).multiply(list[s]!.turn);
      }
    },
  };
}
