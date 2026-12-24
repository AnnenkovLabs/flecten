import { Box3, Group, type Object3D, Ray, Raycaster, Vector3 } from "three";
import type { Frame, Hand, Touch, Touchable } from "../contracts";
import { type Aim, createAim } from "./aim";
import { createFinger, type Finger, LEAVE } from "./finger";
import { createItem, FLAT, type Item, inside, place, shown } from "./items";
import { createLaser } from "./laser";
import { createPicker, type Pick } from "./pick";

/** Where the thread leaves the hand, metres along the ray: the front of the mitten or the glove. */
const START = { controller: 0.095, hand: 0.05 } as const;
/** The thread of a hand that points at nothing. */
const IDLE = 0.35;

export interface TouchOptions {
  /** A hand that holds a sword or the whip neither points nor pokes. */
  holding?(side: 0 | 1): boolean;
  /** During a round, what is out of the game: the table with everything on it. */
  away?(): Object3D | undefined;
}

interface State {
  aim: Aim;
  finger: Finger;
  pick: Pick;
  /** What is pressed now, by which way, on which button and for how long. */
  item: Item | undefined;
  box: Box3;
  byRay: boolean;
  held: number;
  squeezing: boolean;
  /** What the laser and the finger were on a frame ago, for the tick on arrival. */
  aimed: Item | undefined;
  aimedAt: number;
  near: Item | undefined;
  nearAt: number;
}

/**
 * Two ways to press at any moment: the fingertip when it is right in front of a button, the laser of
 * the hand otherwise. A trigger or a pinch presses what the laser is on.
 */
export function createTouch(options: TouchOptions = {}): Touch {
  const items = new Set<Item>();
  const live: Item[] = [];
  const raycaster = new Raycaster();
  raycaster.far = 4;
  const ray = new Ray();
  const pick = createPicker();
  const laser = createLaser();
  const object = new Group();
  object.add(laser.object);
  const states: State[] = [0, 1].map(() => ({
    aim: createAim(),
    finger: createFinger(),
    pick: {
      item: undefined,
      index: -1,
      at: new Vector3(),
      distance: 0,
      wall: 0,
    },
    item: undefined,
    box: new Box3(),
    byRay: false,
    held: 0,
    squeezing: false,
    aimed: undefined,
    aimedAt: -1,
    near: undefined,
    nearAt: -1,
  }));
  const local = new Vector3();
  let hovered = new Map<Item, Hand>();
  let hovering = new Map<Item, Hand>();

  /** A round thing has no face to lay light on; it answers with its own movement. */
  function light(item: Item, index: number): void {
    const box = item.spots && item.list[index];
    if (box && box.max.z - box.min.z <= FLAT) laser.light(box, item.object.matrixWorld);
  }

  function release(state: State, hand: Hand): void {
    state.item?.release?.(hand);
    state.item = undefined;
    state.held = 0;
  }

  function press(state: State, item: Item, hand: Hand, at: Vector3, byRay: boolean): void {
    state.item = item;
    state.byRay = byRay;
    state.held = 0;
    item.press?.(hand, at, byRay);
  }

  function draw(state: State, side: 0 | 1, hand: Hand, on: boolean, dt: number): void {
    const { aim, pick: found } = state;
    const beam = laser.beams[side];
    const item = on ? found.item : undefined;
    if (on) {
      const length = item ? found.distance : Math.min(found.wall, IDLE + START[hand.kind]);
      beam.to.copy(aim.origin).addScaledVector(aim.direction, length);
      if (item) beam.to.copy(found.at);
      beam.from
        .copy(aim.origin)
        .addScaledVector(aim.direction, Math.min(START[hand.kind], length * 0.5));
      const box = item?.list[found.index];
      if (box && box.max.z - box.min.z <= FLAT)
        beam.normal.set(0, 0, 1).transformDirection(item!.object.matrixWorld);
      else beam.normal.copy(aim.direction).negate();
    }
    laser.set(side, on, item !== undefined, hand.squeeze, dt);
  }

  function hands(side: 0 | 1, hand: Hand, dt: number, away: boolean): void {
    const state = states[side]!;
    const { aim, finger, pick: found } = state;
    const squeeze = hand.squeeze > (state.squeezing ? 0.3 : 0.7);
    const pulled = squeeze && !state.squeezing;
    state.squeezing = squeeze;
    if (!hand.active || options.holding?.(side)) {
      release(state, hand);
      aim.reset();
      finger.reset();
      found.item = state.aimed = state.near = undefined;
      draw(state, side, hand, false, dt);
      return;
    }
    aim.update(hand, dt);
    finger.feel(hand, live, dt);

    if (state.item) {
      const stays =
        live.includes(state.item) &&
        (state.byRay
          ? squeeze
          : state.box.distanceToPoint(local.copy(hand.tip).applyMatrix4(state.item.inverse)) <
            LEAVE);
      if (stays) {
        state.held += dt;
        state.item.hold?.(hand, state.held);
      } else release(state, hand);
    }

    const { struck, near } = finger;
    if (struck.item && !state.item) {
      state.box.copy(struck.item.list[struck.index]!);
      press(state, struck.item, hand, finger.at, false);
    }
    // One gesture presses one way: a finger on a button puts its own laser out.
    const pointing = !finger.poking && !(state.item && !state.byRay);
    found.wall = 0;
    if (pointing) {
      ray.set(aim.origin, aim.direction);
      pick(ray, live, found);
      aim.lock(found.item ? found.at : undefined);
      if (pulled && found.item && !state.item) {
        raycaster.ray.copy(ray);
        const box = found.item.list[found.index];
        if (box) state.box.copy(box);
        press(state, found.item, hand, found.at, true);
      }
    } else found.item = undefined;

    if (near.item && (near.item !== state.near || near.index !== state.nearAt)) hand.haptic(0.1, 8);
    state.near = near.item;
    state.nearAt = near.index;
    if (near.item) light(near.item, near.index);
    const arrived = found.item !== state.aimed || found.index !== state.aimedAt;
    // No tick for the floor: a laser crosses its edges all the time.
    if (found.item && !found.item.ground && arrived && !pulled) hand.haptic(0.12, 8);
    state.aimed = found.item;
    state.aimedAt = found.index;
    if (found.item) {
      // The finger of this hand or the other may already light it.
      if (found.item !== near.item || found.index !== near.index) light(found.item, found.index);
      hovering.set(found.item, hand);
    }
    if (near.item) hovering.set(near.item, hand);
    // In a round there is no table to point at: the thread shows only when something asks for it.
    draw(state, side, hand, pointing && (!away || live.length > 0), dt);
  }

  return {
    add(touchable: Touchable) {
      const item = createItem(touchable);
      items.add(item);
      return () => items.delete(item);
    },
    update(frame: Frame) {
      const away = options.away?.();
      live.length = 0;
      for (const item of items) {
        if (!shown(item.object) || (away && (!item.spots || inside(item.object, away)))) continue;
        place(item);
        live.push(item);
      }
      laser.dark();
      for (const side of [0, 1] as const) hands(side, frame.hands[side], frame.dt, !!away);
      for (const item of hovered.keys()) if (!hovering.has(item)) item.hover?.(undefined);
      for (const [item, hand] of hovering) if (!hovered.has(item)) item.hover?.(hand);
      [hovered, hovering] = [hovering, hovered];
      hovering.clear();
    },
    raycaster,
    object,
  };
}
