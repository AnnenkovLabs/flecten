/** Getting about the room: the left stick walks, the right one turns, a laser on the floor jumps. */
import { Group, type Vector3 } from "three";
import type { Frame, Touch, Touchable } from "../contracts";
import { CHAIR_Z } from "../room/layout";
import type { Headset } from "../session/headset";
import { createHomeButton } from "./home";
import { hidden, landing, type Place, seatAt, slide } from "./obstacles";
import { createShade } from "./shade";
import { createSpots } from "./spot";

const SPEED = 1.5;
/** Seconds from standing to full speed and back. */
const EASE = 0.15;
const DEAD = 0.2;
const SNAP = Math.PI / 6;
/** The blink, seconds, and how long it takes to close and to open. */
const BLINK = 0.12;
const SHUT = 0.035;
/** No jump shorter than this: a hand resting in the lap points at the person's own feet. */
const NEAR = 0.5;
/** This far from the chair the button home appears, and this near it leaves. */
const AWAY = 1.1;
const BACK = 1;

export interface WalkOptions {
  headset: Pick<Headset, "head" | "move" | "turn" | "home">;
  touch: Touch;
  /** Where the teammate sits now. */
  seat: Vector3;
  /** In a round, or without a headset. */
  off(): boolean;
  /** In the hall and the library: the person turns but does not go about. */
  still?(): boolean;
}

export function createWalk({
  headset,
  touch,
  seat,
  off,
  still: rooted = () => false,
}: WalkOptions) {
  const object = new Group();
  const spots = createSpots();
  const shade = createShade();
  const lit: [Place, Place] = [
    { x: 0, z: 0 },
    { x: 0, z: 0 },
  ];
  let count = 0;
  const target: Place = { x: 0, z: 0 };
  const step: Place = { x: 0, z: 0 };
  const stepped: Place = { x: 0, z: 0 };
  /** Where the blink in progress takes them. */
  let going: "spot" | "chair" | undefined;
  let age = 0;
  let moved = false;
  let vx = 0;
  let vz = 0;
  let turnReady = true;
  let clicked = false;

  const go = (where: "spot" | "chair"): void => {
    if (going || off() || rooted()) return;
    going = where;
    age = 0;
    moved = false;
  };
  const home = createHomeButton(touch, () => go("chair"));

  /** The free point this laser is on, or false. */
  const aimed = (x: number, z: number, into: Place): boolean =>
    landing(x, z, into) && Math.hypot(into.x - headset.head.x, into.z - headset.head.z) >= NEAR;

  const floor: Touchable = {
    object: new Group(),
    ground: true,
    cast({ ray, far }) {
      if (off() || rooted() || ray.direction.y > -0.05) return undefined;
      const distance = -ray.origin.y / ray.direction.y;
      if (distance <= 0 || distance > far) return undefined;
      const x = ray.origin.x + ray.direction.x * distance;
      const z = ray.origin.z + ray.direction.z * distance;
      step.x = x;
      step.z = z;
      const spot = lit[count];
      if (!spot || hidden(ray.origin, step) || !aimed(x, z, spot)) return undefined;
      count++;
      return distance;
    },
    press(hand, at) {
      if (going || !aimed(at.x, at.z, target)) return;
      hand.haptic(0.4, 20);
      go("spot");
    },
  };
  touch.add(floor);
  object.add(spots.object, shade.object, home.object);

  function walk(frame: Frame): void {
    const [left, right] = frame.hands;
    const { x, y } = left.stick;
    const tilt = Math.hypot(x, y);
    const speed =
      tilt < DEAD || going || rooted()
        ? 0
        : (SPEED * Math.min(1, (tilt - DEAD) / (1 - DEAD))) / tilt;
    // Stick right is the person's right, stick forward (negative y) is where they look.
    const sin = Math.sin(headset.head.yaw);
    const cos = Math.cos(headset.head.yaw);
    const dx = (x * cos + y * sin) * speed - vx;
    const dz = (y * cos - x * sin) * speed - vz;
    const gap = Math.hypot(dx, dz);
    const part = gap > 0 ? Math.min(1, ((SPEED / EASE) * frame.dt) / gap) : 0;
    vx += dx * part;
    vz += dz * part;
    if (rooted()) vx = vz = 0;
    if (vx !== 0 || vz !== 0) {
      step.x = headset.head.x + vx * frame.dt;
      step.z = headset.head.z + vz * frame.dt;
      slide(headset.head, step, stepped);
      headset.move(stepped.x - headset.head.x, stepped.z - headset.head.z);
    }
    const turn = right.stick.x;
    if (Math.abs(turn) < 0.3) turnReady = true;
    else if (turnReady && Math.abs(turn) > 0.7 && !going) {
      turnReady = false;
      headset.turn(-Math.sign(turn) * SNAP);
    }
    if (left.stickDown && !clicked) go("chair");
    clicked = left.stickDown;
  }

  function blink(dt: number): number {
    if (!going) return 0;
    // Never more than a frame at a time: the move must happen while the eyes are shut.
    age += Math.min(dt, 1 / 72);
    if (!moved && age >= SHUT) {
      moved = true;
      if (going === "chair") headset.home();
      else headset.move(target.x - headset.head.x, target.z - headset.head.z);
    }
    if (age >= BLINK) going = undefined;
    return Math.max(0, Math.min(1, age / SHUT, (BLINK - age) / SHUT));
  }

  return {
    object,
    /** After `touch.update`, which casts the lasers on the floor. */
    update(frame: Frame): void {
      const still = off();
      floor.object.visible = !still && !rooted();
      seatAt(seat.x, seat.z);
      if (still) {
        going = undefined;
        vx = vz = 0;
        count = 0;
      } else walk(frame);
      shade.set(blink(frame.dt), Math.hypot(vx, vz) / SPEED);
      spots.update(frame.dt, lit, going ? 0 : count);
      count = 0;
      const far = Math.hypot(headset.head.x, headset.head.z - CHAIR_Z);
      home.update(
        frame,
        headset.head,
        !still && !rooted() && far > (home.object.visible ? BACK : AWAY),
      );
    },
  };
}
