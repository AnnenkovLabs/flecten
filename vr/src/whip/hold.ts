import { Vector3 } from "three";
import type { Frame, Hand } from "../contracts";
import type { Bundle } from "./bundle";
import { layOut } from "./rest";
import { createPose, type Pose } from "./sim";
import { HANDLE } from "./specs";
import type { World } from "./world";

/** Where the handle is: resting on the table, in a hand, flying back, falling in, or settling into the coil. */
export type Where = "rest" | "held" | "back" | "fall" | "settle";

export interface Hold {
  readonly pose: Pose;
  readonly where: Where;
  /** The hand that has it. */
  readonly hand: Hand | undefined;
  /** True when the table had moved and the coil was laid on it anew. */
  update(frame: Frame, busy: boolean): boolean;
  /** The straps have been solved for this frame: ease them into the coil when settling. */
  after(dt: number): void;
  /** It drops onto its place from above. */
  drop(): void;
}

const BACK = 0.55;
const SETTLE = 0.35;
const DROP = 0.6;

export function createHold(bundle: Bundle, world: World): Hold {
  const home = createPose();
  const pose = createPose();
  const from = createPose();
  let where: Where = "rest";
  let side = -1;
  let hand: Hand | undefined;
  let since = 0;
  let lost = 0;
  let height = 0;
  let falling = 0;
  const squeezing = [false, false];
  const seen = { x: Number.NaN, y: 0, z: 0, cos: 0 };
  const point = new Vector3();
  const direction = new Vector3();
  const middle = new Vector3();
  const across = new Vector3();
  const axisHome = new Vector3();
  const sideHome = new Vector3();
  const arrays = [bundle.strands.at, bundle.echo.at];
  const was = arrays.map((one) => new Float64Array(one.length));
  const laid = arrays.map((one) => new Float64Array(one.length));

  /** Near the handle or the coil, or pointing at them. */
  function reaches(one: Hand): boolean {
    middle.set(
      pose.x + pose.ax * HANDLE * 0.5,
      pose.y + pose.ay * HANDLE * 0.5,
      pose.z + pose.az * HANDLE * 0.5,
    );
    if (
      one.tip.distanceTo(middle) < 0.13 ||
      point.setFromMatrixPosition(one.grip).distanceTo(middle) < 0.13
    )
      return true;
    point.setFromMatrixPosition(one.ray);
    direction.set(0, 0, -1).transformDirection(one.ray);
    point.subVectors(middle, point);
    const along = point.dot(direction);
    return along > 0 && along < 2 && point.addScaledVector(direction, -along).length() < 0.09;
  }

  function fromHand(one: Hand): void {
    if (one.kind === "controller") {
      // Held like a rod: it leaves the fist at the thumb, along the grip's -Z.
      direction.set(0, 0, -1).transformDirection(one.grip);
      point.setFromMatrixPosition(one.grip);
      across.set(1, 0, 0).transformDirection(one.grip);
    } else {
      // Pinched: it points where the hand points, a little raised.
      direction.set(0, 0, -1).transformDirection(one.ray);
      direction.y += 0.5;
      direction.normalize();
      point.copy(one.tip);
      across.set(1, 0, 0).transformDirection(one.ray);
    }
    point.addScaledVector(direction, -0.06);
    across.addScaledVector(direction, -across.dot(direction)).normalize();
    // Eased in over the first moment, so it travels into the hand.
    const k = Math.min(1, since / 0.14);
    blend(from, point.x, point.y, point.z, direction, across, k);
  }

  function blend(
    a: Pose,
    x: number,
    y: number,
    z: number,
    axis: Vector3,
    flat: Vector3,
    k: number,
  ): void {
    pose.x = a.x + (x - a.x) * k;
    pose.y = a.y + (y - a.y) * k;
    pose.z = a.z + (z - a.z) * k;
    middle
      .set(a.ax + (axis.x - a.ax) * k, a.ay + (axis.y - a.ay) * k, a.az + (axis.z - a.az) * k)
      .normalize();
    pose.ax = middle.x;
    pose.ay = middle.y;
    pose.az = middle.z;
    across.set(a.sx + (flat.x - a.sx) * k, a.sy + (flat.y - a.sy) * k, a.sz + (flat.z - a.sz) * k);
    across.addScaledVector(middle, -across.dot(middle)).normalize();
    pose.sx = across.x;
    pose.sy = across.y;
    pose.sz = across.z;
  }

  function change(next: Where): void {
    where = next;
    since = 0;
    Object.assign(from, pose);
    if (next !== "held") hand = undefined;
  }

  function settle(): void {
    arrays.forEach((one, i) => {
      was[i]!.set(one);
    });
    layOut(bundle, world, home);
    arrays.forEach((one, i) => {
      laid[i]!.set(one);
      one.set(was[i]!);
    });
    change("settle");
  }

  return {
    pose,
    get where() {
      return where;
    },
    get hand() {
      return hand;
    },
    update(frame, busy) {
      since += frame.dt;
      for (let i = 0; i < 2; i++) {
        const one = frame.hands[i]!;
        const now = one.active && one.grab > (squeezing[i] ? 0.3 : 0.7);
        const pulled = now && !squeezing[i];
        squeezing[i] = now;
        if (pulled && !busy && where !== "held" && where !== "fall" && reaches(one)) {
          change("held");
          side = i;
          lost = 0;
        }
      }
      if (where === "held") {
        const one = frame.hands[side]!;
        hand = one;
        // A moment without tracking is not letting go.
        lost = one.active ? 0 : lost + frame.dt;
        if (busy || lost > 0.35 || (one.active && !squeezing[side])) change("back");
        else if (one.active) fromHand(one);
      }
      if (where === "back" || where === "fall" || where === "settle") {
        direction.set(home.ax, home.ay, home.az);
        across.set(home.sx, home.sy, home.sz);
      }
      if (where === "back") {
        const t = Math.min(1, since / BACK);
        blend(
          from,
          home.x,
          home.y,
          home.z,
          axisHome.copy(direction),
          sideHome.copy(across),
          t * t * (3 - 2 * t),
        );
        pose.y += Math.sin(Math.PI * t) * 0.17;
        if (t === 1) settle();
      } else if (where === "fall") {
        falling -= 9.81 * frame.dt;
        height += falling * frame.dt;
        if (height < 0) {
          height = 0;
          falling = -falling * 0.32;
        }
        Object.assign(pose, home);
        pose.y += height;
        if (since > 1.3) settle();
      } else if (where === "rest") {
        return layOutIfMoved();
      }
      return false;
    },
    after(dt) {
      if (where !== "settle") return;
      const t = Math.min(1, (since + dt) / SETTLE);
      const k = t * t * (3 - 2 * t);
      arrays.forEach((one, i) => {
        const a = was[i]!,
          b = laid[i]!;
        for (let n = 0; n < one.length; n++) one[n] = a[n]! + (b[n]! - a[n]!) * k;
      });
      bundle.strands.old.set(bundle.strands.at);
      Object.assign(pose, home);
      if (t === 1) where = "rest";
    },
    drop() {
      layOut(bundle, world, home);
      Object.assign(pose, home);
      height = DROP;
      falling = 0;
      pose.y += height;
      bundle.reset(pose);
      change("fall");
    },
  };

  /** The table was moved (or this is the first frame): the coil goes with it. */
  function layOutIfMoved(): boolean {
    const { top } = world;
    if (top.x === seen.x && top.y === seen.y && top.z === seen.z && top.cos === seen.cos)
      return false;
    Object.assign(seen, { x: top.x, y: top.y, z: top.z, cos: top.cos });
    layOut(bundle, world, home);
    Object.assign(pose, home);
    return true;
  }
}
