// The sweep a blade leaves: light along the arc of its outer quarter, gone towards the hand and with age,
// drawn to a point at its tail.
import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  type Color,
  DoubleSide,
  DynamicDrawUsage,
  Mesh,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";

const SAMPLES = 72;
const STEPS = 6;
/** Seconds a trail lasts at rest, what speed adds to it, and the most. */
const FADE = 0.12;
const LONGER = 0.004;
const LONGEST = 0.16;
/** Where across the blade the light has its rows, 1 the tip, and how much each one shines. */
const ROWS = [1.005, 0.95, 0.82, 0.6] as const;
const SHINE = [0.8, 0.6, 0.07, 0] as const;
const R = ROWS.length;

export interface Trail {
  object: Mesh;
  /** A blade that was just drawn starts clean. */
  start(hand: number, base: Vector3, way: Vector3): void;
  /** Where the blade is this frame; `strength` 0 leaves nothing, `boost` is a hit's brightening. */
  push(
    hand: number,
    base: Vector3,
    way: Vector3,
    length: number,
    dt: number,
    speed: number,
    strength: number,
    boost: number,
  ): void;
}

export function createTrail(tones: readonly Color[]): Trail {
  const geometry = new BufferGeometry();
  const attribute = (size: number): BufferAttribute =>
    new BufferAttribute(new Float32Array(SAMPLES * R * 2 * size), size).setUsage(DynamicDrawUsage);
  const positions = attribute(3);
  const colors = attribute(4);
  const index: number[] = [];
  for (let s = 0; s < 2; s++)
    for (let i = 0; i < SAMPLES - 1; i++) {
      const a = (s * SAMPLES + i) * R;
      for (let row = 0; row < R - 1; row++)
        index.push(a + row, a + row + 1, a + row + R, a + row + 1, a + row + R + 1, a + row + R);
    }
  geometry.setIndex(index);
  geometry.setAttribute("position", positions);
  geometry.setAttribute("color", colors);
  const object = new Mesh(
    geometry,
    new ShaderMaterial({
      vertexColors: true,
      transparent: true,
      depthWrite: false,
      side: DoubleSide,
      blending: AdditiveBlending,
      vertexShader:
        "varying vec4 v; void main() { v = color; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }",
      fragmentShader: `varying vec4 v; void main() { gl_FragColor = v;\n${FINISH} }`,
    }),
  );
  object.frustumCulled = false;

  const history = [0, 1].map(() => ({
    points: new Float32Array(SAMPLES * R * 3),
    age: new Float32Array(SAMPLES).fill(1),
    strength: new Float32Array(SAMPLES),
    head: 0,
    base: new Vector3(),
    way: new Vector3(),
  }));
  const mid = new Vector3();
  const along = new Vector3();

  return {
    object,
    start(hand, base, way) {
      const past = history[hand]!;
      past.age.fill(1);
      past.base.copy(base);
      past.way.copy(way);
    },
    push(hand, base, way, length, dt, speed, strength, boost) {
      const past = history[hand]!;
      for (let i = 0; i < SAMPLES; i++) past.age[i]! += dt;
      // Sub-frame samples turn the edge along its arc instead of chording across it.
      for (let k = 1; k <= STEPS; k++) {
        const t = k / STEPS;
        mid.lerpVectors(past.base, base, t);
        along.lerpVectors(past.way, way, t).normalize();
        const at = (past.head + 1) % SAMPLES;
        past.head = at;
        for (let row = 0; row < R; row++) {
          const out = length * ROWS[row]!;
          past.points[(at * R + row) * 3] = mid.x + along.x * out;
          past.points[(at * R + row) * 3 + 1] = mid.y + along.y * out;
          past.points[(at * R + row) * 3 + 2] = mid.z + along.z * out;
        }
        past.age[at] = dt * (1 - t);
        past.strength[at] = strength;
      }
      past.base.copy(base);
      past.way.copy(way);

      const life = Math.min(LONGEST, FADE + speed * LONGER);
      const tone = tones[hand]!;
      for (let i = 0; i < SAMPLES; i++) {
        const at = (past.head - i + SAMPLES) % SAMPLES;
        const fade = Math.max(0, 1 - past.age[at]! / life);
        const alpha = fade * fade * fade * past.strength[at]! * (1 + boost * 0.5);
        const vertex = (hand * SAMPLES + i) * R;
        const tip = at * R * 3;
        const narrow = fade;
        for (let row = 0; row < R; row++) {
          // The older a sample, the nearer all its rows are to the tip: the tail ends in a point.
          const from = (at * R + row) * 3;
          positions.setXYZ(
            vertex + row,
            past.points[tip]! + (past.points[from]! - past.points[tip]!) * narrow,
            past.points[tip + 1]! + (past.points[from + 1]! - past.points[tip + 1]!) * narrow,
            past.points[tip + 2]! + (past.points[from + 2]! - past.points[tip + 2]!) * narrow,
          );
          // White just behind the blade.
          const white = Math.max(0, fade - 0.85) * 2;
          colors.setXYZW(
            vertex + row,
            tone.r + (1 - tone.r) * white,
            tone.g + (1 - tone.g) * white,
            tone.b + (1 - tone.b) * white,
            alpha * SHINE[row]!,
          );
        }
      }
      positions.needsUpdate = colors.needsUpdate = true;
    },
  };
}
