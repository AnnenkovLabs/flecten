/** The blank book's way: it lies on the table, is carried by a hand or flies by itself, and stands on the shelf. */
import { type Matrix4, Quaternion, Vector3 } from "three";
import type { Hand } from "../contracts";

/** A hand this near its middle takes hold of the book. */
const TAKE = 0.16;
/** Let go this near the empty place, it goes in. */
const NEAR = 0.35;
/** And anywhere this far out towards the shelves: past a bent arm, ahead, between the knees and the head. */
const REACH = 0.6;
const SPREAD = (70 * Math.PI) / 180;
const FLIGHT = 0.8;
const SLIDE = 0.3;
const RETURN = 0.5;

export interface Pose {
  position: Vector3;
  quaternion: Quaternion;
}

/** Whether a book let go at `point` of the library goes onto the shelf. */
export function lands(point: Vector3, slot: Vector3): boolean {
  if (point.distanceTo(slot) < NEAR) return true;
  if (Math.hypot(point.x, point.z) < REACH || point.y < 0.6 || point.y > 1.9) return false;
  return Math.abs(Math.atan2(point.x, -point.z)) <= SPREAD;
}

export type NewBookState = "table" | "held" | "flying" | "returning" | "shelved";

export function createNewBook(options: {
  table: Pose;
  slot: Pose;
  /** Where the library's own zero is in the world. */
  origin: Vector3;
  landed(): void;
}) {
  const { table, slot, origin } = options;
  const position = table.position.clone();
  const quaternion = table.quaternion.clone();
  const from: Pose = { position: new Vector3(), quaternion: new Quaternion() };
  const offset: Pose = { position: new Vector3(), quaternion: new Quaternion() };
  const at = new Vector3();
  const turn = new Quaternion();
  const scale = new Vector3();
  const goal = new Vector3();
  const grabbed = [0, 0];
  let state: NewBookState = "table";
  let holder: Hand | undefined;
  let age = 0;
  let span = FLIGHT;

  const grip = (matrix: Matrix4): void => {
    matrix.decompose(at, turn, scale);
    at.sub(origin);
  };

  function send(next: "flying" | "returning", seconds: number): void {
    holder = undefined;
    from.position.copy(position);
    from.quaternion.copy(quaternion);
    state = next;
    span = seconds;
    age = 0;
  }

  function take(hand: Hand): void {
    holder = hand;
    state = "held";
    grip(hand.grip);
    offset.quaternion.copy(turn).invert();
    offset.position.copy(position).sub(at).applyQuaternion(offset.quaternion);
    offset.quaternion.multiply(quaternion);
    hand.haptic(0.5, 25);
  }

  function carry(hand: Hand, dt: number): void {
    grip(hand.grip);
    goal.copy(offset.position).applyQuaternion(turn).add(at);
    turn.multiply(offset.quaternion);
    // It has weight: it follows the hand a little behind.
    const k = 1 - Math.exp(-dt * 16);
    position.lerp(goal, k);
    quaternion.slerp(turn, k);
  }

  function travel(dt: number): void {
    age = Math.min(span, age + dt);
    const k = age / span;
    const eased = k * k * (3 - 2 * k);
    const to = state === "flying" ? slot : table;
    position.lerpVectors(from.position, to.position, eased);
    position.y += Math.sin(Math.PI * k) * (span === FLIGHT ? 0.16 : 0.04);
    quaternion.slerpQuaternions(from.quaternion, to.quaternion, eased);
    if (age < span) return;
    if (state === "returning") state = "table";
    else {
      state = "shelved";
      options.landed();
    }
  }

  return {
    position,
    quaternion,
    get state() {
      return state;
    },
    get holder() {
      return holder;
    },
    /** A laser press: the whole way by itself. A hand that is at the book takes it instead. */
    press(hand: Hand): void {
      at.copy(hand.tip).sub(origin);
      if (state === "table" && at.distanceTo(position) >= TAKE) send("flying", FLIGHT);
    },
    reset(): void {
      state = "table";
      holder = undefined;
      position.copy(table.position);
      quaternion.copy(table.quaternion);
    },
    update(hands: readonly [Hand, Hand], dt: number): void {
      for (const side of [0, 1] as const) {
        const hand = hands[side];
        const pulled = hand.active && hand.grab > 0.6 && grabbed[side]! <= 0.6;
        grabbed[side] = hand.active ? hand.grab : 0;
        if (!pulled || (state !== "table" && state !== "returning")) continue;
        at.copy(hand.tip).sub(origin);
        if (at.distanceTo(position) < TAKE) take(hand);
      }
      if (holder?.active && holder.grab > 0.3) carry(holder, dt);
      else if (holder) {
        holder.haptic(0.25, 15);
        if (lands(position, slot.position)) send("flying", SLIDE);
        else send("returning", RETURN);
      }
      if (state === "flying" || state === "returning") travel(dt);
    },
  };
}
