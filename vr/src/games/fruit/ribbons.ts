// The sheet of juice that leaves along the blade's path: one glossy film with a thick bright rim, holes
// opening in it until it breaks into drops, all within a quarter of a second.
import {
  BufferAttribute,
  BufferGeometry,
  Color,
  DoubleSide,
  DynamicDrawUsage,
  Mesh,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../../room/glsl";
import type { Juice } from "./juice";
import { LIGHT, LIGHT_GLSL } from "./light";
import { noiseTexture } from "./noise";

const SHEETS = 14;
const SEGMENTS = 12;
const LIFE = 0.26;
/** Share of its life after which the film has broken and leaves as drops. */
const BREAKS = 0.6;

export interface Ribbons {
  object: Mesh;
  /** `way` along the blade's path, `speed` the blade's, `length` and `width` of the sheet in metres. */
  throw(
    at: Vector3,
    way: Vector3,
    lift: Vector3,
    speed: number,
    length: number,
    width: number,
    tone: Color,
  ): void;
  update(dt: number, eyes: Vector3): void;
  clear(): void;
}

interface Sheet {
  age: number;
  width: number;
  tone: Color;
  seed: number;
  at: Vector3[];
  velocity: Vector3[];
}

export function createRibbons(juice: Juice): Ribbons {
  const vertices = SHEETS * (SEGMENTS + 1) * 2;
  const geometry = new BufferGeometry();
  const attribute = (size: number): BufferAttribute =>
    new BufferAttribute(new Float32Array(vertices * size), size).setUsage(DynamicDrawUsage);
  const position = attribute(3);
  const tone = attribute(3);
  /** Along, across, age and seed. */
  const look = attribute(4);
  /** Length and half width of the film, in metres. */
  const size = attribute(2);
  geometry.setAttribute("position", position);
  geometry.setAttribute("tone", tone);
  geometry.setAttribute("look", look);
  geometry.setAttribute("size", size);
  const index: number[] = [];
  for (let s = 0; s < SHEETS; s++)
    for (let i = 0; i < SEGMENTS; i++) {
      const a = (s * (SEGMENTS + 1) + i) * 2;
      index.push(a, a + 1, a + 2, a + 1, a + 3, a + 2);
    }
  geometry.setIndex(index);
  const object = new Mesh(
    geometry,
    new ShaderMaterial({
      uniforms: { ...LIGHT, noise: { value: noiseTexture() } },
      transparent: true,
      depthWrite: false,
      side: DoubleSide,
      vertexShader: /* glsl */ `
        attribute vec3 tone;
        attribute vec4 look;
        attribute vec2 size;
        varying vec3 vTone;
        varying vec4 vLook;
        varying vec2 vSize;
        void main() {
          vTone = tone;
          vLook = look;
          vSize = size;
          gl_Position = projectionMatrix * viewMatrix * vec4(position, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform sampler2D noise;
        varying vec3 vTone;
        varying vec4 vLook;
        varying vec2 vSize;
        ${LIGHT_GLSL}
        void main() {
          float u = vLook.x, age = vLook.z, seed = vLook.w;
          float len = vSize.x, wide = max(vSize.y, 0.001);
          vec2 p = vec2(u * len, vLook.y * wide);
          float wob = texture2D(noise, vec2(u * 0.28 + seed, seed * 3.0)).g - 0.5;
          // Liquid has no straight line or true circle in it: everything is read through a slow warp.
          vec2 warp = vec2(texture2D(noise, p * 1.3 + seed).g, texture2D(noise, p * 1.3 + seed + 0.47).g) - 0.5;
          p += warp * wide * (0.7 + age);
          // Narrow at the tail, broad and round at the front, with a few soft lobes.
          float half_ = wide * (0.2 + 0.6 * smoothstep(0.0, 0.55, u)) * (1.0 + wob * 0.8);
          float d = min(half_ - length(vec2(max(p.x - (len - half_), 0.0), p.y)), p.x * 0.45);
          d -= age * age * wide * 0.3;
          // Two or three holes open and grow into one another.
          for (int i = 0; i < 3; i++) {
            float luck = fract(seed * 7.31 + float(i) * 0.618);
            vec2 c = vec2(len * (0.3 + 0.24 * float(i) + 0.08 * luck), wide * (luck - 0.5) * 0.9);
            float r = (age - 0.2 - 0.18 * luck) * wide * 1.25;
            // Drawn out the way it flies.
            d = min(d, length((p - c) * vec2(0.5, 1.15)) - max(r, -wide));
          }
          // Then the threads left over bead up.
          d -= smoothstep(0.55, 1.0, age) * wide * (0.2 + 0.18 * sin(p.x / wide * 7.0 + p.y / wide * 5.0 + seed * 20.0));
          float edge = smoothstep(0.0, fwidth(d) * 1.5 + 1e-5, d);
          if (edge <= 0.02) discard;
          float roll = wide * 0.2 * (1.0 - 0.35 * age);
          float rim = smoothstep(roll, roll * 0.4, d);
          // Which way the rim faces on the screen: its upper left side takes the light.
          vec2 out_ = -normalize(vec2(dFdx(d), dFdy(d)) + 1e-6);
          float facing = dot(out_, vec2(-0.45, 0.89));
          float band = smoothstep(roll * 0.05, roll * 0.3, d) * smoothstep(roll * 0.85, roll * 0.45, d);
          vec3 col = vTone * (0.72 + 0.2 * wob);
          col = mix(col, vTone * 1.45, rim);
          col *= 1.0 - 0.3 * rim * max(-facing, 0.0);
          col += mix(vTone, vec3(1.0, 0.96, 0.92), 0.7) * band * smoothstep(0.4, 0.92, facing) * 0.75;
          // One long gleam down the body of the film.
          col += vec3(0.3) * smoothstep(0.16, 0.0, abs(p.y / half_ - 0.34 - wob * 0.5)) * (1.0 - rim);
          col += vec3(1.0, 0.72, 0.25) * gold * band * 1.4;
          gl_FragColor = vec4(col, edge * mix(0.62 + 0.3 * smoothstep(0.0, 0.5, wob + 0.25), 0.97, rim) * (1.0 - smoothstep(0.82, 1.0, age)));
          ${FINISH}
        }`,
    }),
  );
  object.frustumCulled = false;
  object.visible = false;
  const sheets: Sheet[] = Array.from({ length: SHEETS }, () => ({
    age: LIFE,
    width: 0,
    tone: new Color(),
    seed: 0,
    at: Array.from({ length: SEGMENTS + 1 }, () => new Vector3()),
    velocity: Array.from({ length: SEGMENTS + 1 }, () => new Vector3()),
  }));
  let next = 0;
  const tangent = new Vector3();
  const side = new Vector3();
  const view = new Vector3();

  return {
    object,
    throw(at, way, lift, speed, length, width, colour) {
      const sheet = sheets[next]!;
      next = (next + 1) % SHEETS;
      sheet.age = 0;
      sheet.width = width;
      sheet.tone.copy(colour);
      sheet.seed = (next * 0.371) % 1;
      const fast = Math.min(3.4, 0.9 + speed * 0.2);
      for (let i = 0; i <= SEGMENTS; i++) {
        const k = i / SEGMENTS;
        sheet.at[i]!.copy(at)
          .addScaledVector(way, (k - 0.45) * length * 0.7)
          .addScaledVector(lift, Math.sin(k * Math.PI) * length * 0.22);
        // The front runs ahead and the tail stays behind: it stretches.
        sheet.velocity[i]!.copy(way)
          .multiplyScalar(fast * (0.12 + 0.88 * k * k))
          .addScaledVector(lift, Math.sin(k * Math.PI * 1.5) * 0.8);
        sheet.velocity[i]!.y += 0.35;
      }
    },
    update(dt, eyes) {
      let live = false;
      for (let s = 0; s < SHEETS; s++) {
        const sheet = sheets[s]!;
        if (sheet.age >= LIFE) continue;
        const before = sheet.age / LIFE;
        sheet.age += dt;
        const k = sheet.age / LIFE;
        const gone = k >= 1;
        live ||= !gone;
        for (let i = 0; i <= SEGMENTS; i++) {
          sheet.velocity[i]!.y -= 3.4 * dt;
          sheet.velocity[i]!.multiplyScalar(1 - 2.2 * dt);
          sheet.at[i]!.addScaledVector(sheet.velocity[i]!, dt);
          // Where the film breaks it goes on as drops.
          if (before < BREAKS && k >= BREAKS && i % 2 === 1)
            juice.drop(
              sheet.at[i]!,
              sheet.velocity[i]!,
              sheet.tone,
              0.005 + ((i * 0.37 + sheet.seed) % 1) * 0.007,
            );
        }
        const length = sheet.at[0]!.distanceTo(sheet.at[SEGMENTS]!);
        // It spreads as it flies.
        const half = gone ? 0 : sheet.width * 0.8 * (0.6 + 0.8 * k - 0.35 * k * k);
        for (let i = 0; i <= SEGMENTS; i++) {
          const u = i / SEGMENTS;
          const point = sheet.at[i]!;
          tangent.subVectors(sheet.at[Math.min(SEGMENTS, i + 1)]!, sheet.at[Math.max(0, i - 1)]!);
          side.crossVectors(tangent, view.subVectors(eyes, point)).normalize();
          const vertex = (s * (SEGMENTS + 1) + i) * 2;
          for (let e = 0; e < 2; e++) {
            const way = e === 0 ? -1 : 1;
            position.setXYZ(
              vertex + e,
              point.x + side.x * half * way,
              point.y + side.y * half * way,
              point.z + side.z * half * way,
            );
            tone.setXYZ(vertex + e, sheet.tone.r, sheet.tone.g, sheet.tone.b);
            look.setXYZW(vertex + e, u, way, Math.min(1, k), sheet.seed);
            size.setXY(vertex + e, length, half);
          }
        }
        position.needsUpdate = tone.needsUpdate = look.needsUpdate = size.needsUpdate = true;
      }
      object.visible = live;
    },
    clear() {
      for (const sheet of sheets) sheet.age = LIFE;
      position.array.fill(0);
      position.needsUpdate = true;
      object.visible = false;
    },
  };
}
