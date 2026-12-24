// Fruit and pieces in the air: their flight, their landing and what a blade's plane makes of them.
import { type Matrix4, Quaternion, Vector3, Vector4 } from "three";
import type { Target } from "../types";
import { BOMB, BOMB_GROW } from "./bomb";
import { DRAG, FALL } from "./field";
import { girth, KINDS } from "./kinds";
import type { Stage, Surface } from "./stage";

const POOL = 72;
/** Seconds a piece that has come down lies before it shrinks away. */
const LIES = 0.5;
const SHRINK = 0.3;

export interface Body {
  live: boolean;
  kind: number;
  /** The planes of the cuts, in fruit space; what lies beyond one is gone. */
  a: Vector4;
  b: Vector4;
  cuts: number;
  /** World place of the body's middle, and where that middle sits in fruit space. */
  at: Vector3;
  centre: Vector3;
  velocity: Vector3;
  turn: Quaternion;
  axis: Vector3;
  spin: number;
  age: number;
  /** Seconds before a blade can take it, again. */
  cool: number;
  scale: number;
  /** Seconds since it first touched something, -1 while in the air. */
  down: number;
  bomb: boolean;
  /** Which fan it flies in, and which hand and way of stroke it was thrown for. */
  fan: number;
  hand: number;
  angle: number;
  /** Seconds from launch to the top of its arc. */
  rise: number;
}

export interface Bodies {
  list: readonly Body[];
  launch(kind: number, from: Vector3, velocity: Vector3, spin: number): Body | undefined;
  /**
   * Two pieces in place of `body`: `normal` and `offset` are the cut in fruit space, `push` the world
   * speed that drives them apart and `drift` what both take from the blade.
   */
  split(
    body: Body,
    normal: Vector3,
    offset: number,
    push: number,
    drift: Vector3,
    eyes: Vector3,
  ): void;
  /** `landed` is called once for what touches the wall or the ground; `gone` for one that leaves. */
  move(
    step: number,
    landed: (body: Body, surface: Surface, normal: Vector3) => void,
    gone: (body: Body) => void,
  ): void;
  /** Its place as drawn. */
  matrix(body: Body, out: Matrix4): Matrix4;
  /** Writes the whole ones still to be cut into `into`; answers how many. */
  targets(into: Target[]): number;
  clear(): void;
}

/** How much larger than its shape is drawn it flies. */
export const growOf = (body: Body): number => (body.bomb ? BOMB_GROW : KINDS[body.kind]!.grow);

/** The radius that stands for a body or a piece, in metres: smaller with every cut. */
export const radiusOf = (body: Body): number =>
  body.bomb ? BOMB * BOMB_GROW : girth(KINDS[body.kind]!) * [1, 0.8, 0.65][body.cuts]!;

export function createBodies(stage: Stage): Bodies {
  const list: Body[] = Array.from({ length: POOL }, () => ({
    live: false,
    kind: 0,
    a: new Vector4(),
    b: new Vector4(),
    cuts: 0,
    at: new Vector3(),
    centre: new Vector3(),
    velocity: new Vector3(),
    turn: new Quaternion(),
    axis: new Vector3(1, 0, 0),
    spin: 0,
    age: 0,
    cool: 0,
    scale: 1,
    down: -1,
    bomb: false,
    fan: 0,
    hand: 0,
    angle: 0,
    rise: 0,
  }));
  const spun = new Quaternion();
  const world = new Vector3();
  const touch = new Vector3();
  const normal = new Vector3();
  const offset = new Vector3();
  const size = new Vector3();
  const n = new Vector3();
  const from = new Vector3();
  const centre = new Vector3();
  const first = new Vector4();
  const facing = new Quaternion();
  const speed = new Vector3();
  const facingEye = new Vector3();
  let thrown = 0;

  const free = (): Body | undefined => list.find((body) => !body.live);

  const launch = (kind: number, at: Vector3, velocity: Vector3, spin: number): Body | undefined => {
    const body = free();
    if (!body) return;
    thrown++;
    Object.assign(body, { live: true, kind, cuts: 0, age: 0, cool: 0, scale: 1, down: -1 });
    Object.assign(body, { bomb: false, fan: 0, hand: 0, angle: 0, rise: 0, spin });
    body.a.set(0, 0, 0, 1);
    body.b.set(0, 0, 0, 1);
    body.at.copy(at);
    body.centre.set(0, 0, 0);
    body.velocity.copy(velocity);
    body.turn.setFromAxisAngle(body.axis.set(0, 1, 0), thrown * 2.4);
    // Leaning and tumbling slowly enough to show what it is.
    spun.setFromAxisAngle(body.axis.set(1, 0, 0), ((thrown * 0.73) % 1) - 0.5);
    body.turn.premultiply(spun);
    body.axis.set(Math.sin(thrown * 2.3), 0.5, Math.cos(thrown * 1.7)).normalize();
    return body;
  };

  return {
    list,
    launch,
    split(body, cut, at, push, drift, eyes) {
      const kind = KINDS[body.kind]!;
      centre.copy(body.centre);
      const reach = Math.hypot(kind.r * cut.x, kind.h * cut.y, kind.r * cut.z);
      const d = Math.max(-reach * 0.6, Math.min(reach * 0.6, at));
      first.copy(body.a);
      from.copy(body.at);
      facing.copy(body.turn);
      speed.copy(body.velocity);
      const gap = radiusOf(body) * 0.1;
      const { cuts, kind: of } = body;
      body.live = false;
      for (const side of [1, -1]) {
        const piece = free();
        if (!piece) return;
        Object.assign(piece, { live: true, kind: of, age: 0, cool: 0.13, scale: 1, down: -1 });
        Object.assign(piece, { bomb: false, fan: 0, rise: 0, cuts: cuts + 1 });
        const plane = cuts === 0 ? piece.a : piece.b;
        if (cuts === 0) piece.b.set(0, 0, 0, 1);
        else piece.a.copy(first);
        plane.set(cut.x * side, cut.y * side, cut.z * side, d * side);
        // The middle of what is left lies half way between the cut and the far side.
        piece.centre.copy(centre).addScaledVector(cut, -cut.dot(centre) + (d - side * reach) / 2);
        piece.turn.copy(facing);
        offset.subVectors(piece.centre, centre).multiplyScalar(kind.grow);
        piece.at.copy(offset.applyQuaternion(facing)).add(from);
        n.copy(cut).applyQuaternion(facing);
        piece.velocity
          .copy(speed)
          .add(drift)
          .addScaledVector(n, -side * push);
        // Parted already in the frame of the cut.
        piece.at.addScaledVector(n, -side * gap);
        // Each half rolls its open face towards the eyes, then settles into a slow tumble.
        piece.axis
          .copy(n)
          .multiplyScalar(side)
          .cross(facingEye.subVectors(eyes, piece.at).normalize());
        piece.axis.x += (((thrown * 0.61) % 1) - 0.5) * 0.5;
        piece.axis.y += (((thrown * 0.37) % 1) - 0.5) * 0.5;
        piece.axis.normalize();
        piece.spin = 4.5 + ((thrown++ * 0.83) % 1) * 3;
      }
    },
    move(step, landed, gone) {
      for (const body of list) {
        if (!body.live) continue;
        body.age += step;
        body.cool -= step;
        body.velocity.y -= FALL * step;
        if (body.cuts === 0) {
          const air = Math.exp(-DRAG * step);
          body.velocity.x *= air;
          body.velocity.z *= air;
        }
        body.at.addScaledVector(body.velocity, step);
        spun.setFromAxisAngle(body.axis, body.spin * step);
        body.turn.premultiply(spun);
        if (body.cuts > 0 && body.spin > 0.9) body.spin *= Math.exp(-step * 3.4);
        const radius = radiusOf(body);
        // What would touch first: under it, or ahead of it towards the wall.
        touch.copy(body.at);
        touch.y -= radius * 0.55;
        world
          .copy(body.velocity)
          .setY(0)
          .setLength(radius * 0.8);
        if (body.velocity.y < 0 || body.cuts > 0) {
          const surface =
            stage.hit(touch, normal) ?? stage.hit(touch.copy(body.at).add(world), normal);
          if (surface) {
            if (body.down < 0) {
              body.down = 0;
              landed(body, surface, normal);
            }
            const into = body.velocity.dot(normal);
            if (into < 0) body.velocity.addScaledVector(normal, -into * 1.25).multiplyScalar(0.4);
            body.spin *= 0.6;
            if (surface === "floor") body.at.y = Math.max(body.at.y, touch.y + radius * 0.55);
          }
        }
        if (body.down >= 0) {
          body.down += step;
          body.scale = Math.min(1, 1 - (body.down - LIES) / SHRINK);
          if (body.scale <= 0) body.live = false;
        }
        if (body.at.y < -0.6 && body.velocity.y < 0) {
          body.live = false;
          gone(body);
        }
      }
    },
    matrix(body, out) {
      size.setScalar(Math.max(0.001, body.scale) * growOf(body));
      offset.copy(body.centre).multiply(size).applyQuaternion(body.turn);
      return out.compose(world.subVectors(body.at, offset), body.turn, size);
    },
    targets(into) {
      let n = 0;
      for (const body of list) {
        if (!body.live || body.cuts > 0 || body.down >= 0 || body.age < 0.2 || body.cool > 0)
          continue;
        into[n] ??= { kind: "fruit", position: new Vector3(), hand: 0, angle: 0, due: 0 };
        const target: Target = into[n++]!;
        target.kind = body.bomb ? "bomb" : "fruit";
        target.position.copy(body.at);
        target.hand = body.hand;
        target.angle = body.angle;
        // Seconds to the top of the arc: the natural moment to swing.
        target.due = body.rise - body.age;
      }
      return n;
    },
    clear() {
      for (const body of list) body.live = false;
    },
  };
}
