/**
 * The springs of the plush behind. Each half has its own heavy swing (2.8 Hz) with a quicker shiver on top
 * (9 Hz, gone in under half a second); they press against each other, flick the tail and tug the body. Body units.
 */
import { Vector2, Vector3, Vector4 } from "three";
import type { Seat } from "./sdf";

const SWING = { w: Math.PI * 5.6, zeta: 0.12 };
const SHIVER = { w: Math.PI * 18, zeta: 0.14 };
const BODY = { w: Math.PI * 4.8, zeta: 0.3 };
const TAIL = { w: Math.PI * 9, zeta: 0.09 };
/** A half never travels further than this share of its width: about 4 cm on the teammate. */
const LIMIT = 0.34;

interface Mass {
  at: Vector3;
  speed: Vector3;
}
const mass = (): Mass => ({ at: new Vector3(), speed: new Vector3() });

export interface Bounce {
  uniforms: {
    /** Half gap, height, depth and radius of the cushions. */
    seatAt: { value: Vector4 };
    push: { value: Vector3[] };
    /** The way the last blow drove each one. */
    blow: { value: Vector3[] };
    /** Where it landed, in rest space, and seconds since. */
    struck: { value: Vector4[] };
    force: { value: Vector2 };
    wag: { value: Vector3 };
  };
  /** How much further back than its middle a half reaches its own width: where blows meet it. */
  behind: number;
  /** How far the whole body is knocked. */
  body: Vector3;
  /** A blow on cushion 0 (+x) or 1: rest point, unit direction in body space, metres per second. */
  hit(side: 0 | 1, point: Vector3, direction: Vector3, speed: number): void;
  step(dt: number): void;
}

export function createBounce(seat: Seat | undefined): Bounce {
  const { x, y, z, r } = seat ?? { x: 0, y: 0, z: 0, r: 1 };
  const swing = [mass(), mass()];
  const shiver = [mass(), mass()];
  const body = mass();
  const tail = mass();
  const push = [new Vector3(), new Vector3()];
  const blow = [new Vector3(0, 0, 1), new Vector3(0, 0, 1)];
  const struck = [new Vector4(0, 0, 0, 9), new Vector4(0, 0, 0, 9)];
  const force = new Vector2();
  const pull = new Vector3();
  const between = new Vector3();

  const spring = (
    m: Mass,
    { w, zeta }: { w: number; zeta: number },
    extra: Vector3 | undefined,
    h: number,
  ): void => {
    pull
      .copy(m.at)
      .multiplyScalar(-w * w)
      .addScaledVector(m.speed, -2 * zeta * w);
    if (extra) pull.add(extra);
    m.speed.addScaledVector(pull, h);
    m.at.addScaledVector(m.speed, h);
  };
  const clamp = (m: Mass, limit: number): void => {
    const far = m.at.length();
    if (far <= limit) return;
    m.at.multiplyScalar(limit / far);
    const outward = m.speed.dot(m.at) / limit;
    if (outward > 0) m.speed.addScaledVector(m.at, -outward / limit);
  };
  const extra = new Vector3();
  const together = (i: number): Vector3 => {
    const mine = swing[i]!.at;
    const other = swing[1 - i]!.at;
    // A weak tug through the cloth, and a hard shove once they press into each other.
    extra
      .copy(other)
      .sub(mine)
      .multiplyScalar(0.07 * SWING.w * SWING.w);
    between
      .set((i === 0 ? 2 : -2) * x, 0, 0)
      .add(mine)
      .sub(other);
    const pressed = 2 * x - 0.02 - between.length();
    if (pressed > 0) extra.addScaledVector(between.normalize(), pressed * SWING.w * SWING.w * 1.6);
    return extra;
  };

  return {
    uniforms: {
      seatAt: { value: new Vector4(x, y, z, r) },
      push: { value: push },
      blow: { value: blow },
      struck: { value: struck },
      force: { value: force },
      wag: { value: tail.at },
    },
    behind: (seat?.deep ?? r) - r,
    body: body.at,
    hit(side, point, direction, speed) {
      const kick = Math.min(3.3, 1 + speed * 0.46);
      swing[side]!.speed.addScaledVector(direction, kick).clampLength(0, 3.6);
      // The shiver runs across the blow as much as along it.
      between
        .set(direction.y - direction.z * 0.3, direction.z * 0.8, direction.x * 0.5)
        .normalize();
      shiver[side]!.speed.addScaledVector(direction, kick * 0.6)
        .addScaledVector(between, kick * 0.5)
        .clampLength(0, 4);
      tail.speed
        .addScaledVector(direction, kick * 0.6)
        .addScaledVector(between, kick * 0.7)
        .clampLength(0, 4);
      body.speed.addScaledVector(direction, kick * 0.2).clampLength(0, 1.2);
      blow[side]!.addScaledVector(direction, 2).normalize();
      struck[side]!.set(point.x, point.y, point.z, 0);
      force.setComponent(side, Math.min(1, 0.45 + speed * 0.12));
    },
    step(dt) {
      const span = Math.min(dt, 0.05);
      const steps = Math.max(1, Math.ceil(span * 360));
      const h = span / steps;
      for (let s = 0; s < steps; s++) {
        for (let i = 0; i < 2; i++) {
          spring(swing[i]!, SWING, together(i), h);
          clamp(swing[i]!, r * LIMIT);
          spring(shiver[i]!, SHIVER, undefined, h);
          clamp(shiver[i]!, r * 0.2);
        }
        spring(body, BODY, undefined, h);
        spring(tail, TAIL, undefined, h);
        clamp(tail, 0.13);
      }
      for (let i = 0; i < 2; i++) {
        push[i]!.copy(swing[i]!.at)
          .add(shiver[i]!.at)
          .clampLength(0, r * LIMIT);
        struck[i]!.w = Math.min(9, struck[i]!.w + span);
      }
    },
  };
}
