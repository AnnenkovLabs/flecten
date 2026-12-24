import { type Box3, Vector3 } from "three";
import type { Hand } from "../contracts";
import { FLAT, type Item, type Spot } from "./items";

/** A tip this near the front of a button presses it. */
const POKE = 0.006;
export const LEAVE = 0.018;
/** From this far in front the finger, not the laser, has the button. */
const POKING = 0.03;
const LIGHT = 0.06;
/** A press is a motion towards the button, metres a second: a resting hand drifts slower. */
const SPEED = 0.04;

export interface Finger {
  /** Right in front of a button: the hand's laser is out. */
  readonly poking: boolean;
  /** The button the finger is at or coming to. */
  near: Spot;
  /** The button it pressed this frame, and where. */
  struck: Spot;
  at: Vector3;
  feel(hand: Hand, items: readonly Item[], dt: number): void;
  reset(): void;
}

const tip = new Vector3();
const before = new Vector3();
const middle = new Vector3();

/** How far outside the outline of a flat button a point is. */
const over = (box: Box3, p: Vector3): number =>
  Math.max(0, box.min.x - p.x, p.x - box.max.x, box.min.y - p.y, p.y - box.max.y);

export function createFinger(): Finger {
  const near: Spot = { item: undefined, index: -1 };
  const struck: Spot = { item: undefined, index: -1 };
  const at = new Vector3();
  /** The things the tip has been in front of: only those can be struck, so never from behind. */
  const armed = new Set<Item>();
  let poking = false;

  return {
    near,
    struck,
    at,
    get poking() {
      return poking;
    },
    reset() {
      armed.clear();
      near.item = struck.item = undefined;
      poking = false;
    },
    feel(hand, items, dt) {
      poking = false;
      near.item = struck.item = undefined;
      let closest = Infinity;
      let hit = Infinity;
      for (const item of items) {
        if (item.cast) continue;
        tip.copy(hand.tip).applyMatrix4(item.inverse);
        before.copy(hand.previousTip).applyMatrix4(item.inverse);
        middle.lerpVectors(before, tip, 0.5);
        let close = false;
        let front = false;
        for (let i = 0; i < item.list.length; i++) {
          const box = item.list[i]!;
          const flat = box.max.z - box.min.z <= FLAT;
          const aside = flat ? over(box, tip) : 0;
          // Height over the front of a flat button, or the distance to a round thing.
          const up = flat ? tip.z - box.max.z : box.distanceToPoint(tip);
          const beside = aside <= 0.008 && up > (flat ? -0.012 : -1);
          if (beside && up < POKING) poking = true;
          if (beside && up < LIGHT) {
            close = true;
            if (aside + Math.abs(up) < closest) {
              closest = aside + Math.abs(up);
              near.item = item;
              near.index = i;
            }
          }
          if (aside <= 0.015 && up > 0.012 && up < 0.08) front = true;
          if (!armed.has(item)) continue;
          let touched: boolean;
          if (flat) {
            const approach = before.z - tip.z > SPEED * dt;
            // A fast finger can cross a sheet between two frames; the middle of its path counts too.
            const there = (p: Vector3) =>
              p.z - box.max.z <= POKE && p.z - box.max.z > -0.06 && over(box, p) <= 0.003;
            touched = approach && (there(tip) || there(middle));
          } else touched = up < POKE || box.distanceToPoint(middle) < POKE;
          if (touched && aside < hit) {
            hit = aside;
            struck.item = item;
            struck.index = i;
            const edge = flat ? 0.001 : 0;
            at.copy(tip);
            if (flat)
              at.set(
                Math.min(box.max.x - edge, Math.max(box.min.x + edge, tip.x)),
                Math.min(box.max.y - edge, Math.max(box.min.y + edge, tip.y)),
                box.max.z,
              );
            at.applyMatrix4(item.object.matrixWorld);
          }
        }
        if (front) armed.add(item);
        else if (!close) armed.delete(item);
      }
      // One press for one poke: it has to come back out in front before the next.
      if (struck.item) armed.delete(struck.item);
    },
  };
}
