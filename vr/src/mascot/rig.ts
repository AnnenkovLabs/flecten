import { type BufferGeometry, Float32BufferAttribute, Quaternion, Vector3, Vector4 } from "three";
import { type Bounce, createBounce } from "./bounce";
import type { Character } from "./characters";
import { CUSHIONS } from "./cushion-shader";
import { halfOf, seatOf } from "./sdf";

/** Absolute elevation and forward swing of one arm, the elbow's two turns, and a plush stretch. */
export interface ArmPose {
  lift: number;
  reach: number;
  bend: number;
  curl: number;
  stretch: number;
}
export interface BodyBend {
  twist: number;
  pitch: number;
  roll: number;
  perk: number;
}

export interface Skeleton {
  /** Elevation of the arm as it was sewn. */
  rest: number;
  uniforms: {
    shoulder: { value: Vector3 };
    elbow: { value: Vector3 };
    axis: { value: Vector3 };
    /** Right upper, right fore, left upper, left fore. */
    turns: { value: Vector4[] };
    stretch: { value: [number, number] };
    bend: { value: Vector4 };
    base: { value: number };
    tall: { value: number };
  } & Bounce["uniforms"];
  /** The springs behind. */
  bounce: Bounce;
  pose(right: ArmPose, left: ArmPose, bend: BodyBend): void;
  /** Where a rest-pose point of the body is now. `arm` is the side whose hand it belongs to. */
  deform(point: Vector3, arm?: 1 | -1): Vector3;
}

const smooth = (a: number, b: number, x: number): number => {
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};

export function handOf(character: Character): Vector3 {
  const { shoulder, hand, radius } = character.arm;
  const length = Math.hypot(hand[0] - shoulder[0], hand[1] - shoulder[1]);
  // Natural limbs end at their tip; sewn ones reach their radius further.
  const extra = radius > 0 ? radius * 0.8 : 0.04;
  return new Vector3(
    hand[0] + ((hand[0] - shoulder[0]) / length) * extra,
    hand[1] + ((hand[1] - shoulder[1]) / length) * extra,
    0.05,
  );
}

/** Vertex weights from position alone: how far along an arm each point lies, and how close to it. */
export function weigh(geometry: BufferGeometry, character: Character): void {
  const { shoulder, radius } = character.arm;
  const hand = handOf(character);
  const axis = new Vector3(hand.x - shoulder[0], hand.y - shoulder[1], 0);
  const length = axis.length();
  axis.divideScalar(length);
  const reach = radius > 0 ? radius : 0.22;
  const position = geometry.getAttribute("position");
  const out = new Float32Array(position.count * 3);
  for (let i = 0; i < position.count; i++) {
    const x = position.getX(i);
    const side = x >= 0 ? 1 : -1;
    const dx = Math.abs(x) - shoulder[0];
    const dy = position.getY(i) - shoulder[1];
    const along = (dx * axis.x + dy * axis.y) / length;
    const off = Math.abs(dx * -axis.y + dy * axis.x);
    // Nothing under the face moves with an arm, so eyes stay where they were sewn.
    const near =
      (1 - smooth(reach * 1.15, reach * 2.1, off)) *
      smooth(0.27, Math.max(0.5, shoulder[0] * 0.95), Math.abs(x));
    out.set([side, smooth(-0.04, 0.4, along) * near, smooth(0.42, 0.74, along) * near], i * 3);
  }
  geometry.setAttribute("arm", new Float32BufferAttribute(out, 3));
  geometry.setAttribute("seat", new Float32BufferAttribute(weighSeat(geometry, character), 4));
}

/** Per vertex: which half (0 left to 1 right, blended across the crease), how much behind, how far out, how much tail. */
function weighSeat(geometry: BufferGeometry, character: Character): Float32Array {
  const seat = seatOf(character);
  const position = geometry.getAttribute("position");
  const out = new Float32Array(position.count * 4);
  if (!seat) return out;
  for (let i = 0; i < position.count; i++) {
    const [x, y, z] = [position.getX(i), position.getY(i), position.getZ(i)];
    const off = halfOf(seat, Math.abs(x) - seat.x, y, z);
    const tail = 1 - smooth(0, 0.06, Math.hypot(x, y - seat.tail.y, z - seat.tail.z) - seat.tail.r);
    const weight =
      (1 - smooth(0, seat.high * 0.85, off)) * (1 - smooth(-0.3, 0.02, z)) * (1 - tail);
    out.set(
      [
        smooth(-0.1, 0.1, x),
        weight,
        Math.min(1, Math.max(0, (seat.z - z) / (seat.deep * 0.85))),
        tail,
      ],
      i * 4,
    );
  }
  return out;
}

export function createSkeleton(character: Character, base: number, tall: number): Skeleton {
  const { shoulder } = character.arm;
  const hand = handOf(character);
  const start = new Vector3(shoulder[0], shoulder[1], 0.02);
  const elbow = start.clone().lerp(hand, 0.54);
  const axis = hand.clone().sub(start).normalize();
  const rest = Math.atan2(hand.y - start.y, hand.x - start.x);
  const turns = [
    new Vector4(0, 0, 0, 1),
    new Vector4(0, 0, 0, 1),
    new Vector4(0, 0, 0, 1),
    new Vector4(0, 0, 0, 1),
  ];
  const bounce = createBounce(seatOf(character));
  const uniforms: Skeleton["uniforms"] = {
    ...bounce.uniforms,
    shoulder: { value: start },
    elbow: { value: elbow },
    axis: { value: axis },
    turns: { value: turns },
    stretch: { value: [1, 1] },
    bend: { value: new Vector4() },
    base: { value: base },
    tall: { value: tall },
  };
  const Y = new Vector3(0, 1, 0);
  const Z = new Vector3(0, 0, 1);
  const a = new Quaternion();
  const b = new Quaternion();
  const set = (out: Vector4, side: number, lift: number, reach: number): void => {
    a.setFromAxisAngle(Y, -side * reach);
    b.setFromAxisAngle(Z, side * lift);
    a.multiply(b);
    out.set(a.x, a.y, a.z, a.w);
  };
  const q = new Quaternion();
  const pivot = new Vector3();
  const turn = (point: Vector3, at: Vector3, side: number, value: Vector4): void => {
    pivot.set(at.x * side, at.y, at.z);
    point
      .sub(pivot)
      .applyQuaternion(q.set(value.x, value.y, value.z, value.w))
      .add(pivot);
  };
  const along = new Vector3();
  return {
    rest,
    uniforms,
    bounce,
    pose(right, left, bend) {
      [right, left].forEach((arm, i) => {
        const side = i === 0 ? 1 : -1;
        set(turns[i * 2]!, side, arm.lift - rest, arm.reach);
        set(turns[i * 2 + 1]!, side, arm.curl, arm.bend);
        uniforms.stretch.value[i] = arm.stretch;
      });
      uniforms.bend.value.set(bend.twist, bend.pitch, bend.roll, bend.perk);
    },
    deform(point, arm) {
      if (arm) {
        const index = arm === 1 ? 0 : 1;
        along.set(axis.x * arm, axis.y, axis.z);
        pivot.set(start.x * arm, start.y, start.z);
        const far = Math.max(0, along.dot(point) - along.dot(pivot));
        point.addScaledVector(along, far * (uniforms.stretch.value[index]! - 1));
        turn(point, elbow, arm, turns[index * 2 + 1]!);
        turn(point, start, arm, turns[index * 2]!);
      }
      const [twist, pitch, roll, perk] = [
        uniforms.bend.value.x,
        uniforms.bend.value.y,
        uniforms.bend.value.z,
        uniforms.bend.value.w,
      ];
      const h = Math.min(1, Math.max(0, (point.y - base) / tall));
      point.y += perk * 0.11 * smooth(0.62, 1, h) - base;
      // Same order as the shader: roll, then pitch, then twist.
      const cr = Math.cos(roll * h);
      const sr = Math.sin(roll * h);
      point.set(point.x * cr - point.y * sr, point.x * sr + point.y * cr, point.z);
      const cp = Math.cos(pitch * h);
      const sp = Math.sin(pitch * h);
      point.set(point.x, point.y * cp - point.z * sp, point.y * sp + point.z * cp);
      const turned = twist * h;
      const ct = Math.cos(turned);
      const st = Math.sin(turned);
      point.set(point.x * ct + point.z * st, point.y + base, point.z * ct - point.x * st);
      return point;
    },
  };
}

/** The GLSL twin of `deform`, shared by the fur, the core and the shadow pass. */
export const SKIN = /* glsl */ `
  attribute vec3 arm;
  uniform vec3 shoulder, elbow, axis;
  uniform vec4 turns[4];
  uniform vec2 stretch;
  uniform vec4 bend;
  uniform float base, tall;
  vec3 spin(vec3 v, vec4 q) { return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
  vec4 part(vec4 q, float w) { return normalize(mix(vec4(0.0, 0.0, 0.0, 1.0), q, w)); }
  ${CUSHIONS}
  void skin(inout vec3 p, inout vec3 n) {
    cushions(p, n);
    int i = arm.x > 0.0 ? 0 : 1;
    vec3 flip = vec3(arm.x, 1.0, 1.0);
    vec3 from = shoulder * flip;
    vec3 mid = elbow * flip;
    vec3 along = axis * flip;
    p += along * max(0.0, dot(p - from, along)) * ((i == 0 ? stretch.x : stretch.y) - 1.0) * arm.y;
    vec4 fore = part(turns[i * 2 + 1], arm.z);
    p = mid + spin(p - mid, fore);
    n = spin(n, fore);
    vec4 upper = part(turns[i * 2], arm.y);
    p = from + spin(p - from, upper);
    n = spin(n, upper);
    float h = clamp((p.y - base) / tall, 0.0, 1.0);
    p.y += bend.w * 0.11 * smoothstep(0.62, 1.0, h) - base;
    float cr = cos(bend.z * h), sr = sin(bend.z * h);
    float cp = cos(bend.y * h), sp = sin(bend.y * h);
    float turned = bend.x * h;
    float ct = cos(turned), st = sin(turned);
    mat3 turn = mat3(ct, 0.0, -st, 0.0, 1.0, 0.0, st, 0.0, ct) * mat3(1.0, 0.0, 0.0, 0.0, cp, sp, 0.0, -sp, cp) * mat3(cr, sr, 0.0, -sr, cr, 0.0, 0.0, 0.0, 1.0);
    p = turn * p;
    n = turn * n;
    p.y += base;
  }
`;
