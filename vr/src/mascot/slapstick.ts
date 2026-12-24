/**
 * The hidden game: the teammate hops onto the table and stands there the way the person turns it, at first
 * with its back to them. A blow makes it start, hop on the spot and nod as someone who means to do better;
 * it never turns by itself.
 */
import { type Group, type Mesh, Quaternion, Vector3 } from "three";
import { createBlobs } from "../room/effects";
import { TABLE } from "../room/layout";
import type { Pose } from "./channels";
import { createFluff } from "./fluff";
import type { Plush } from "./plush";

/** Clear of the laptop, the mug and the client's board. */
const PERCH = { x: 0, z: -0.84 };
const HOP = 0.6;
/** Seconds from a blow until it has nodded and is calm again. */
const REACT = 1.7;
/** Radians of turning by hand between two of its small steps. */
const STEP = 0.35;
/** How near a cushion a blow still counts, and how soon the same one can be struck again. */
const NEAR = 0.06;
const AGAIN = 0.09;

const clamp01 = (v: number): number => Math.max(0, Math.min(1, v));
const wrap = (a: number): number => Math.atan2(Math.sin(a), Math.cos(a));
const bump = (t: number, at: number, half: number): number =>
  Math.max(0, 1 - ((t - at) / half) ** 2);

export function createSlapstick(plush: Plush, root: Group, color: number) {
  const { bounce } = plush.skeleton;
  const seat = bounce.uniforms.seatAt.value;
  const cushions = [
    { center: new Vector3(), radius: seat.w * plush.scale },
    { center: new Vector3(), radius: seat.w * plush.scale },
  ];
  const fluff = createFluff(color);
  root.add(fluff.points);
  const shadow: Mesh = createBlobs([[0, 0, 0, 0.17, 0.13, 0.65]]);
  shadow.visible = false;

  let backed = false;
  let perch = 0;
  /** How it stands towards the person: 0 its back, a quarter turn its side. Kept for the next time. */
  let stance = 0;
  /** Its facing in the room; it stays when the person walks round it. */
  let stands: number | undefined;
  /** Seconds since the last blow. */
  let since = REACT;
  let turned = 0;
  let clock = 0;
  let blush = 0;
  const quiet = [0, 0];
  const point = new Vector3();
  const way = new Vector3();
  const turn = new Quaternion();

  return {
    cushions,
    shadow,
    get backed(): boolean {
      return backed;
    },
    /** On the table with both feet: it can be turned. */
    get standing(): boolean {
      return backed && perch === 1;
    },
    /** The person pulls it round by this angle. */
    turnBy(angle: number): void {
      if (stands === undefined) return;
      stands += angle;
      stance = wrap(stance + angle);
      turned += Math.abs(angle);
    },
    turnBack(on: boolean): void {
      if (on === backed) return;
      backed = on;
      stands = undefined;
      since = REACT;
    },
    swat(at: Vector3, velocity: Vector3): boolean {
      const first = cushions[0]!.center.distanceTo(at);
      const second = cushions[1]!.center.distanceTo(at);
      const side = first <= second ? 0 : 1;
      const cushion = cushions[side]!;
      if (Math.min(first, second) > cushion.radius + NEAR || quiet[side]! > 0) return false;
      quiet[side] = AGAIN;
      const speed = velocity.length();
      // Where it landed, on the cushion's surface at rest.
      plush.body.worldToLocal(point.copy(at)).sub(bounce.uniforms.push.value[side]!);
      way.set(side === 0 ? seat.x : -seat.x, seat.y, seat.z - bounce.behind);
      point.sub(way).setLength(seat.w).add(way);
      // Into the body from behind, bent the way the blow was travelling.
      plush.body.getWorldQuaternion(turn).invert();
      way.copy(velocity).applyQuaternion(turn).normalize();
      way.z += 1.2;
      bounce.hit(side, point, way.normalize(), speed);
      since = 0;
      blush = 1;
      root.getWorldQuaternion(turn).invert();
      way.copy(velocity).applyQuaternion(turn).normalize().negate();
      way.y += 0.5;
      fluff.burst(side, root.worldToLocal(point.copy(at)), way);
      return true;
    },
    /** Over the mood's pose. Returns extra height in body heights. */
    act(dt: number, facing: number, user: number, target: Pose): number {
      perch = clamp01(perch + ((backed ? 1 : -1) * dt) / HOP);
      clock += dt;
      quiet[0]! -= dt;
      quiet[1]! -= dt;
      blush = Math.max(0, blush - dt / 2.5);
      plush.face.blush.value = blush;
      // A crouch before the leap and a squash on landing.
      if (perch > 0 && perch < 1)
        target.squash -= 0.14 * (bump(perch, 0.08, 0.1) + bump(perch, 0.94, 0.08));
      since += dt;
      if (backed) {
        stands ??= facing + wrap(user + Math.PI + stance - facing);
        target.facing = stands;
        // Leaning a little, swaying; the eyes stay on the person as far as they go.
        target.pitch = 0.2 * Math.max(0, Math.cos(stance));
        target.twist = 0;
        target.roll = Math.sin(clock * 1.7) * 0.05;
        target.rLift = target.lLift = -0.4;
        target.rReach = target.lReach = 0.15;
        target.rBend = target.lBend = target.rCurl = target.lCurl = 0;
        target.rStretch = target.lStretch = 1;
        const off = wrap(user - facing);
        target.lookX = Math.max(-1, Math.min(1, off * 0.9));
        target.lookY = 0;
      }
      // Pulled round, it patters along on its feet.
      const steps = Math.abs(Math.sin((turned / STEP) * Math.PI)) * 0.035;
      if (since >= REACT) return backed ? steps : 0;
      target.lidLow = 0;
      if (since < 0.6) {
        target.browRaise = 1;
        target.browWorry = 0.45;
        target.lidUp = -0.1;
        target.open = 0.5;
        target.round = 1;
        if (backed) target.rLift = target.lLift = 0.9 * bump(since, 0.2, 0.35) - 0.4;
      } else {
        // It sets its brows and nods: right, noted.
        target.browRaise = -0.5;
        target.browWorry = -0.8;
        target.lidUp = 0.2;
        target.smile = 0.45;
        if (since > 0.75 && since < 1.35) target.pitch += Math.sin((since - 0.75) * 19) * 0.16;
      }
      return steps + 0.09 * bump(since, 0.24, 0.18);
    },
    /** Moves `at`, where the mood would have it, towards the table, and lets blows knock it about. */
    place(at: Vector3, facing: number, stool: Vector3): void {
      const eased = perch * perch * (3 - 2 * perch);
      at.set(
        at.x + (PERCH.x - at.x) * eased,
        at.y + (TABLE.y - 0.008 - at.y) * eased + Math.sin(Math.PI * perch) * 0.17,
        at.z + (PERCH.z - at.z) * eased,
      );
      const push = bounce.body;
      way
        .set(
          push.x * Math.cos(facing) + push.z * Math.sin(facing),
          0,
          push.z * Math.cos(facing) - push.x * Math.sin(facing),
        )
        .multiplyScalar(plush.scale);
      at.add(way);
      if (perch < 0.5) stool.add(way);
      shadow.position.set(PERCH.x, TABLE.y + 0.0025, PERCH.z);
      shadow.visible = perch > 0.6;
      shadow.scale.setScalar(
        clamp01((perch - 0.6) * 2.5) * (1 - Math.min(0.5, Math.max(0, at.y - TABLE.y) * 3)),
      );
    },
    /** After the body has been posed: the springs, the live spheres, the fibres. */
    settle(dt: number): void {
      bounce.step(dt);
      fluff.update(dt);
      for (let side = 0; side < 2; side++) {
        const push = bounce.uniforms.push.value[side]!;
        const squash = Math.max(
          -0.5,
          Math.min(0.55, push.dot(bounce.uniforms.blow.value[side]!) / seat.w),
        );
        point.set(side === 0 ? seat.x : -seat.x, seat.y, seat.z - bounce.behind).add(push);
        plush.body.localToWorld(plush.skeleton.deform(point));
        cushions[side]!.center.copy(point);
        cushions[side]!.radius = seat.w * plush.scale * (1 - squash * 0.15);
      }
    },
  };
}
