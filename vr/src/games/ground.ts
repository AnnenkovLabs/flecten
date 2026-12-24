// What lies under and around the person in a round, and how a drawn edge comes to rest on the hard of it.
import { Quaternion, Vector3 } from "three";
import { DECK } from "./arena/deck";
import { ground } from "./arena/land";
import { TRACK } from "./arena/layout";
import { type Edge, LIMIT } from "./clash";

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
  /** Where the drawn edge lies on it, in world space. */
  at: Vector3;
}

export interface Stop {
  /** World turn about the grip that keeps the drawn edge out of the ground. */
  turn: Quaternion;
  state: Resting;
  /** `held` is the turn the drawn edge already has; `origin` is where the arena stands. */
  update(edge: Edge, held: Quaternion, origin: Vector3, dt: number): void;
}

/** Points along the edge that are kept above the ground, tip first. */
const ALONG = [1, 0.75, 0.5, 0.25, 0];
const UP = new Vector3(0, 1, 0);

export function createStop(): Stop {
  const turn = new Quaternion();
  const state: Resting = {
    touching: false,
    began: false,
    speed: 0,
    matter: "ice",
    at: new Vector3(),
  };
  const point = new Vector3();
  const axis = new Vector3();
  const worst = new Vector3();
  return {
    turn,
    state,
    update(edge, held, origin, dt) {
      turn.identity();
      let most = 0;
      for (let i = 0; edge.live && i < ALONG.length; i++) {
        point.lerpVectors(edge.base, edge.tip, ALONG[i]!).sub(edge.grip).applyQuaternion(held);
        const reach = point.length();
        point.add(edge.grip);
        const { y, matter } = surface(point.x - origin.x, point.z - origin.z);
        if (matter === "snow" || point.y >= y + 0.006) continue;
        // The angle that lifts this point of the edge, seen from the grip, back to the surface.
        const lift =
          Math.asin(Math.max(-1, Math.min(1, (y + 0.006 - edge.grip.y) / reach))) -
          Math.asin(Math.max(-1, Math.min(1, (point.y - edge.grip.y) / reach)));
        if (lift <= most) continue;
        most = lift;
        worst.copy(point);
        state.matter = matter;
      }
      const touching = most > 0;
      state.began = touching && !state.touching;
      state.touching = touching;
      if (!touching) return;
      axis.subVectors(worst, edge.grip).cross(UP);
      // Straight down there is no side to turn to: any one will do.
      if (axis.lengthSq() < 1e-6) axis.set(1, 0, 0);
      turn.setFromAxisAngle(axis.normalize(), Math.min(LIMIT, most));
      state.at.copy(worst).sub(edge.grip).applyQuaternion(turn).add(edge.grip);
      state.speed = dt > 0 ? edge.tip.distanceTo(edge.lastTip) / dt : 0;
    },
  };
}
