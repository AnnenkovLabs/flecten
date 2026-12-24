// What lies under and around the person in a round, and where a drawn edge dips into the hard of it.
import { Vector3 } from "three";
import { DECK } from "./arena/deck";
import { ground } from "./arena/land";
import { TRACK } from "./arena/layout";
import type { Edge } from "./clash";

export type Matter = "wood" | "ice" | "snow";

const found = { y: 0, matter: "snow" as Matter };

/** Height and matter at a point of the arena's own floor plan. The answer is reused by the next call. */
export function surface(x: number, z: number): { y: number; matter: Matter } {
  if (x * x + z * z <= (DECK + 0.05) ** 2) {
    found.y = 0;
    found.matter = "wood";
  } else if (Math.abs(x) <= TRACK.half && z <= TRACK.near && z >= TRACK.far) {
    found.y = -0.012;
    found.matter = "ice";
  } else {
    // The banks ploughed up along the track, else the slope.
    const off = (Math.abs(x) - 1.5) / 0.2;
    found.y = Math.abs(off) < 1 && z < -1.2 ? -0.05 + 0.1 * Math.sqrt(1 - off * off) : ground(x, z);
    found.matter = "snow";
  }
  return found;
}

export interface Resting {
  touching: boolean;
  began: boolean;
  /** Tip speed in metres per second. */
  speed: number;
  matter: Matter;
  /** Where the edge goes in, on the surface, in world space. */
  at: Vector3;
}

export interface Stop {
  state: Resting;
  /** `origin` is where the arena stands. */
  update(edge: Edge, origin: Vector3, dt: number): void;
}

/** Points along the edge that are looked at, tip first. */
const ALONG = [1, 0.75, 0.5, 0.25, 0];

export function createStop(): Stop {
  const state: Resting = {
    touching: false,
    began: false,
    speed: 0,
    matter: "ice",
    at: new Vector3(),
  };
  const point = new Vector3();
  return {
    state,
    update(edge, origin, dt) {
      let deepest = 0;
      for (let i = 0; edge.live && i < ALONG.length; i++) {
        point.lerpVectors(edge.base, edge.tip, ALONG[i]!);
        const { y, matter } = surface(point.x - origin.x, point.z - origin.z);
        const depth = y + 0.006 - point.y;
        if (matter === "snow" || depth <= deepest) continue;
        deepest = depth;
        state.matter = matter;
        state.at.copy(point).setY(y + 0.006);
      }
      const touching = deepest > 0;
      state.began = touching && !state.touching;
      state.touching = touching;
      if (touching) state.speed = dt > 0 ? edge.tip.distanceTo(edge.lastTip) / dt : 0;
    },
  };
}
