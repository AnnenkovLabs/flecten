import { Group, type Mesh, Object3D, Vector3 } from "three";
import type { Frame, Mate, Mood } from "../contracts";
import { ASIDE, LAPTOP, onFarWall, SEAT, SEAT_HEIGHT, TABLE, WINDOW } from "../room/layout";
import { createAttention } from "./attention";
import { createCard } from "./card";
import { createSprings } from "./channels";
import { CHARACTERS as ALL, type Character, type MascotShape } from "./characters";
import { dance } from "./dance";
import { applyGesture, DURATION, type Gesture } from "./gestures";
import type { PlushLight } from "./material";
import { type Bearings, moodPose } from "./moods";
import { createPlush } from "./plush";
import { createSlapstick } from "./slapstick";
import { createTurning } from "./turning";

const CHARACTERS: Record<MascotShape, Character> = ALL;
const HEIGHT = 0.45;
const WINDOW_AT = onFarWall((WINDOW.u0 + WINDOW.u1) / 2);

export interface Teammate extends Mate {
  readonly mood: Mood;
  /** How far the stool has moved from behind the laptop. */
  readonly offset: Vector3;
  /** Its contact shadow on the table, for the table's group. */
  readonly tableShadow: Mesh;
  update(frame: Frame, shift: { x: number; z: number }): void;
}

const clamp = (v: number, limit = 1): number => Math.max(-limit, Math.min(limit, v));
const wrap = (a: number): number => Math.atan2(Math.sin(a), Math.cos(a));

export function createMate(shape: MascotShape, light: PlushLight, key: () => void): Teammate {
  const plush = createPlush(shape, HEIGHT, light, { cell: 0.066, shells: 3 });
  const root = new Group();
  const card = createCard();
  const mouth = new Object3D();
  root.add(plush.pivot, card, mouth);
  root.position.set(SEAT.x, SEAT_HEIGHT - 0.008, SEAT.z);
  const slapstick = createSlapstick(plush, root, CHARACTERS[shape].light);

  const springs = createSprings();
  const { value, target, velocity } = springs;
  const attention = createAttention(12);
  const offset = new Vector3();
  const bearings: Bearings = {
    user: 0,
    laptop: 0,
    scene: 0,
    window: 2.4,
    relaxed: CHARACTERS[shape].relaxed?.lift ?? plush.skeleton.rest,
    reach: CHARACTERS[shape].relaxed?.reach ?? 0.2,
  };
  const gaze = new Vector3();
  const head = new Vector3();
  const towards = new Vector3();
  const point = new Vector3();
  const right = { lift: 0, reach: 0, bend: 0, curl: 0, stretch: 1 };
  const left = { ...right };
  const bend = { twist: 0, pitch: 0, roll: 0, perk: 0 };

  let mood: Mood = "idle";
  let age = 0;
  let changed = false;
  let gesture: Gesture | undefined;
  let gestureAge = 0;
  let speech = 0;
  let spoken = 0;
  let heard = 0;
  let loud = 0;
  let breath = 0;
  let looking: Vector3 | undefined;
  let lastBearing = 0;
  let glanceIn = 4;
  let glance = 0;
  const floor = new Vector3();
  let dancing = false;
  let beat = 0;
  /** Seconds of cheering left. */
  let joy = 0;

  const play = (next: Gesture): void => {
    gesture = next;
    gestureAge = 0;
    attention.shifted();
  };

  return {
    root,
    mouth,
    offset,
    cushions: slapstick.cushions,
    tableShadow: slapstick.shadow,
    swat: slapstick.swat,
    turnable: createTurning(root, () => slapstick.standing, slapstick.turnBy),
    turnBack(on) {
      slapstick.turnBack(on);
      attention.shifted();
    },
    get mood() {
      return mood;
    },
    setMood(next) {
      if (next === mood) return;
      mood = next;
      age = 0;
      changed = true;
    },
    play,
    dance(at, position) {
      if (at) floor.copy(at);
      dancing = at !== undefined;
      beat = position;
    },
    cheer() {
      joy = 1.7;
    },
    speaking(level) {
      spoken = level;
    },
    hearing(level) {
      heard = level;
    },
    lookAt(to) {
      looking = to ? gaze.copy(to) : undefined;
    },
    update(frame, shift) {
      const { dt, time } = frame;
      age += dt;
      const user = frame.head.position;
      const x = SEAT.x + ASIDE.x * value.aside;
      const z = SEAT.z + ASIDE.z * value.aside;
      bearings.user = dancing
        ? Math.atan2(user.x - floor.x, user.z - floor.z)
        : Math.atan2(user.x - x - shift.x, user.z - z - shift.z);
      bearings.laptop = Math.atan2(LAPTOP.x - x, LAPTOP.z - z) * 0.9;
      bearings.scene = Math.atan2(TABLE.x - (SEAT.x + ASIDE.x), TABLE.z - (SEAT.z + ASIDE.z));
      bearings.window = Math.atan2(WINDOW_AT[0] - x, WINDOW_AT[1] - z) * 0.88;
      moodPose(mood, age, bearings, target);

      const speaking = spoken;
      speech += (speaking - speech) * Math.min(1, dt * (speaking > speech ? 30 : 14));
      loud += (heard - loud) * Math.min(1, dt * (heard > loud ? 9 : 1.8));
      // While it talks it turns to the person, whatever it was doing.
      if (speech > 0.06 && mood !== "showing" && mood !== "working")
        target.facing = bearings.user * 0.8;

      let height = 0;
      if (gesture) {
        gestureAge += dt;
        if (gestureAge >= DURATION[gesture]) gesture = undefined;
        else height = applyGesture(gesture, gestureAge, bearings.user, bearings.scene, target);
      }

      // Anticipation: a new mood first pushes the other way, with a small dip.
      if (changed) {
        changed = false;
        velocity.squash -= 0.9;
        velocity.rLift -= clamp(target.rLift - value.rLift, 1.2) * 2.4;
        velocity.lLift -= clamp(target.lLift - value.lLift, 1.2) * 2.4;
        velocity.pitch -= clamp(target.pitch - value.pitch, 0.4) * 2;
        attention.shifted();
      }

      // Where the eyes go.
      if (dancing) head.set(floor.x, floor.y + HEIGHT * 0.75, floor.z);
      else head.set(x + shift.x, SEAT_HEIGHT + HEIGHT * 0.55, z + shift.z);
      glanceIn -= dt;
      if (glanceIn <= 0) {
        glance = glance > 0 ? 0 : 0.9 + Math.abs(attention.dart.x) * 2;
        glanceIn = glance > 0 ? glance : 3 + Math.abs(attention.dart.y) * 30;
      }
      const atScreen = !dancing && mood === "working" && glance === 0;
      if (dancing) towards.copy(user);
      else if (looking) towards.copy(looking);
      else if (atScreen) towards.set(LAPTOP.x, TABLE.y + 0.14, LAPTOP.z + 0.05);
      else if (mood === "showing") towards.set(TABLE.x, TABLE.y + 0.15, TABLE.z);
      else if (mood === "resting" && speech < 0.06)
        towards.set(WINDOW_AT[0], 1.5, WINDOW_AT[1] - 2);
      else if (mood === "thinking") towards.set(head.x - 0.8, head.y + 0.9, head.z + 0.8);
      else towards.copy(user);
      // In the show it keeps checking that the person follows.
      if (mood === "showing" && glance > 0 && !looking) towards.copy(user);
      towards.sub(head);
      const bearing = Math.atan2(towards.x, towards.z);
      if (Math.abs(wrap(bearing - lastBearing)) > 0.35) attention.shifted();
      lastBearing = bearing;
      const dyaw = wrap(bearing - value.facing);
      const dpitch = Math.atan2(towards.y, Math.hypot(towards.x, towards.z));
      target.twist += clamp(dyaw, 0.9) * 0.3;
      target.lookX = clamp(dyaw * 1.3) + attention.dart.x * (atScreen ? 1.3 : 0.45);
      target.lookY = clamp(dpitch * 1.8) + attention.dart.y * 0.5;

      // Breathing sets the pace of the mood.
      breath += dt * (mood === "resting" ? 1.15 : mood === "working" ? 2 : 1.6);
      const inhale = Math.sin(breath);
      target.squash += inhale * (mood === "resting" ? 0.022 : 0.013);
      target.rLift += inhale * 0.025;
      target.lLift += inhale * 0.025;

      // Its own voice moves the mouth, and a little of the rest of it.
      if (speech > 0.02) {
        const syllable = Math.sin(time * 8.7) * Math.sin(time * 5.3);
        target.open = Math.max(target.open, Math.min(1, speech ** 0.8 * (0.85 + syllable * 0.3)));
        target.round = Math.max(0, Math.sin(time * 6.1 + 1) - 0.45) * 1.5 * Math.min(1, speech * 2);
        target.pitch += Math.sin(time * 4.3) * speech * 0.06;
        target.squash += syllable * speech * 0.02;
        target.browRaise += speech * 0.35;
      }
      // The person's voice draws it closer.
      if (loud > 0.03) {
        target.pitch += loud * 0.12;
        target.perk += loud * 0.5;
        target.browRaise += loud * 0.25;
        if (mood === "listening" && loud - heard > 0.22 && !gesture) play("nod");
      }
      if (mood === "thinking" && !gesture) {
        // Two or three taps on the chin, then a long look up.
        const phase = age % 3.7;
        if (phase < 1.1) target.rBend += Math.max(0, Math.sin(phase * 17)) * 0.28;
      }

      joy = Math.max(0, joy - dt);
      if (dancing) height = dance(beat, Math.min(1, joy * 3), bearings.user, target);
      else {
        // Turned round and round by hand, it comes back the short way.
        if (!slapstick.backed) value.facing = wrap(value.facing);
        height += slapstick.act(dt, value.facing, bearings.user, target);
        // And towards a person who has walked behind it, the short way too.
        if (!slapstick.backed) target.facing = value.facing + wrap(target.facing - value.facing);
      }

      const typing = !dancing && mood === "working" && !gesture && !slapstick.backed && age > 0.5;
      attention.update(dt, typing, key);
      springs.step(dt);

      right.lift = value.rLift - attention.tap(0) * 0.2;
      right.reach = value.rReach;
      right.bend = value.rBend + attention.tap(0) * 0.1;
      right.curl = value.rCurl;
      right.stretch = value.rStretch;
      left.lift = value.lLift - attention.tap(1) * 0.2;
      left.reach = value.lReach;
      left.bend = value.lBend + attention.tap(1) * 0.1;
      left.curl = value.lCurl;
      left.stretch = value.lStretch;
      bend.twist = value.twist;
      bend.pitch = value.pitch + (attention.tap(0) + attention.tap(1)) * 0.012;
      bend.roll = value.roll;
      bend.perk = value.perk;
      plush.skeleton.pose(right, left, bend);

      const f = plush.face;
      f.look.value.set(clamp(value.lookX), clamp(value.lookY));
      const blink = attention.blink;
      f.lids.value.set(
        Math.max(0, Math.min(1, value.lidUp + blink * (1 - value.lidUp))),
        Math.max(0, Math.min(1, value.lidLow)),
      );
      f.brows.value.set(value.browRaise, value.browWorry);
      f.mouth.value.set(
        Math.max(0, value.open),
        value.smile,
        Math.max(0, Math.min(1, value.round)),
        value.shift,
      );

      offset.set(ASIDE.x * value.aside, 0, ASIDE.z * value.aside);
      root.position.set(
        SEAT.x + offset.x + shift.x,
        SEAT_HEIGHT - 0.008,
        SEAT.z + offset.z + shift.z,
      );
      root.rotation.y = value.facing;
      // Bigger out there: it stands a few steps off.
      root.scale.setScalar(dancing ? 1.35 : 1);
      if (dancing) root.position.copy(floor);
      else slapstick.place(root.position, root.rotation.y, offset);
      // A scoot along the table lifts it off the seat a little.
      const scoot = Math.min(1, Math.abs(velocity.aside) * 0.9);
      plush.pivot.position.y =
        (height + scoot * 0.06 * Math.abs(Math.sin(value.aside * 14))) * HEIGHT;
      const squash = value.squash;
      plush.pivot.scale.set(
        plush.scale * (2 - squash),
        plush.scale * squash,
        plush.scale * (2 - squash),
      );

      root.updateMatrixWorld(true);
      plush.mouth(point);
      mouth.position.copy(point);
      plush.body.localToWorld(mouth.position);
      root.worldToLocal(mouth.position);
      card.visible = !dancing && mood === "waiting" && age > 0.25 && !slapstick.backed;
      if (card.visible) {
        // Just beyond the hand, clear of the face.
        plush.hand(1, point);
        point.x += 0.2;
        point.y += 0.14;
        point.z += 0.2;
        plush.body.localToWorld(point);
        root.worldToLocal(point);
        card.position.copy(point);
        const pop = Math.min(1, (age - 0.25) * 4);
        card.scale.setScalar(pop * (1.7 - 0.7 * pop));
        // Turned to the person, whatever the body does.
        card.rotation.set(
          -0.1,
          wrap(bearings.user - value.facing),
          Math.sin(time * 2.1) * 0.05 + 0.06,
        );
      }
      slapstick.settle(dt);
    },
  };
}
