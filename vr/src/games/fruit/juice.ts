// Everything that flies off a cut: glossy drops stretched by their speed that land and stain, and the fine
// short mist around them.
import { Color, CustomBlending, Mesh, NormalBlending, ShaderMaterial, Vector3 } from "three";
import { COVERAGE, FINISH } from "../../room/glsl";
import { seeded } from "../random";
import { quads } from "./instances";
import { LIGHT, LIGHT_GLSL } from "./light";
import { noiseTexture } from "./noise";
import type { Stage } from "./stage";
import type { Stains } from "./stains";

const DROPS = 900;
const PUFFS = 96;
export const GRAVITY = 4;

export interface Juice {
  object: Mesh[];
  /** `stain` metres: the splash it leaves where it lands, 0 for none. `glow` for embers and seeds. */
  drop(
    at: Vector3,
    velocity: Vector3,
    tone: Color,
    size: number,
    stain?: number,
    glow?: number,
  ): void;
  /** A soft cloud that swells from `size` and is gone after `life` seconds. */
  puff(
    at: Vector3,
    velocity: Vector3,
    tone: Color,
    size: number,
    life: number,
    alpha: number,
  ): void;
  update(dt: number): void;
  clear(): void;
}

interface Drop {
  life: number;
  at: Vector3;
  velocity: Vector3;
  tone: Color;
  size: number;
  stain: number;
  glow: number;
}

interface Puff {
  age: number;
  life: number;
  at: Vector3;
  velocity: Vector3;
  tone: Color;
  size: number;
  alpha: number;
}

export function createJuice(stage: Stage, stains: Stains, landed: (size: number) => void): Juice {
  const random = seeded(311);
  const drops = quads(DROPS, { offset: 3, speed: 3, tone: 3, look: 2 });
  const puffs = quads(PUFFS, { offset: 3, tone: 3, look: 3 });
  const dropMesh = new Mesh(
    drops.geometry,
    new ShaderMaterial({
      uniforms: { ...LIGHT },
      ...COVERAGE,
      blending: CustomBlending,
      vertexShader: /* glsl */ `
        attribute vec3 offset, speed, tone;
        attribute vec2 look;
        varying vec3 vTone;
        varying vec2 vP;
        varying float vLong, vGlow;
        void main() {
          vec4 at = viewMatrix * vec4(offset, 1.0);
          vec3 v = mat3(viewMatrix) * speed;
          // What it moves across the view draws it out.
          float len = length(v.xy);
          vec2 axis = len > 0.02 ? v.xy / len : vec2(0.0, -1.0);
          float size = look.x;
          float reach = size + min(len * 0.0065, size * 3.0);
          at.xy += axis * position.x * reach + vec2(-axis.y, axis.x) * position.y * size;
          vP = vec2(position.x * reach / size, position.y);
          vLong = reach / size;
          vGlow = look.y;
          vTone = tone;
          gl_Position = projectionMatrix * at;
        }`,
      fragmentShader: /* glsl */ `
        varying vec3 vTone;
        varying vec2 vP;
        varying float vLong, vGlow;
        ${LIGHT_GLSL}
        void main() {
          // A round head and a tail that thins.
          float back = clamp((vLong - 1.0 - vP.x) / (2.0 * max(vLong - 1.0, 0.001)), 0.0, 1.0);
          float thick = 1.0 - 0.6 * back * step(1.01, vLong);
          vec2 q = vec2(max(abs(vP.x) - (vLong - 1.0), 0.0), vP.y / thick);
          float d = length(q);
          float alpha = smoothstep(1.0, 0.72, d);
          if (alpha <= 0.02) discard;
          float z = sqrt(max(1.0 - d * d, 0.0));
          vec3 col = vTone * (0.55 + 0.5 * z);
          vec2 high = vec2(vP.x - (vLong - 1.0) * 0.5 + 0.28, vP.y - 0.34);
          col += vec3(1.0, 0.96, 0.9) * smoothstep(0.42, 0.1, length(high)) * 0.85;
          col += vTone * smoothstep(0.55, 1.0, d) * 0.35;
          col += vTone * vGlow * 1.3 + vec3(vGlow * 0.3) * z * z;
          col += vec3(1.0, 0.72, 0.25) * gold * (0.5 + 0.5 * sin(time * 20.0 + vP.x * 3.0));
          gl_FragColor = vec4(col, alpha);
          ${FINISH}
        }`,
    }),
  );
  const puffMesh = new Mesh(
    puffs.geometry,
    new ShaderMaterial({
      uniforms: { ...LIGHT, noise: { value: noiseTexture() } },
      transparent: true,
      depthWrite: false,
      blending: NormalBlending,
      vertexShader: /* glsl */ `
        attribute vec3 offset, tone, look;
        varying vec3 vTone;
        varying vec2 vP;
        varying float vAlpha, vSeed;
        void main() {
          vec4 at = viewMatrix * vec4(offset, 1.0);
          at.xy += position.xy * look.x;
          vP = position.xy;
          vAlpha = look.y;
          vSeed = look.z;
          vTone = tone;
          gl_Position = projectionMatrix * at;
        }`,
      fragmentShader: /* glsl */ `
        uniform sampler2D noise;
        varying vec3 vTone;
        varying vec2 vP;
        varying float vAlpha, vSeed;
        void main() {
          float soft = max(0.0, 1.0 - dot(vP, vP));
          vec4 n = texture2D(noise, vP * 0.28 + vSeed);
          float a = soft * smoothstep(0.25, 0.75, n.g * 0.6 + n.r * 0.6) * vAlpha;
          if (a <= 0.004) discard;
          gl_FragColor = vec4(vTone, a);
          ${FINISH}
        }`,
    }),
  );
  dropMesh.frustumCulled = puffMesh.frustumCulled = false;
  puffMesh.renderOrder = 4;

  const pool: Drop[] = Array.from({ length: DROPS }, () => ({
    life: 0,
    at: new Vector3(),
    velocity: new Vector3(),
    tone: new Color(),
    size: 0,
    stain: 0,
    glow: 0,
  }));
  const clouds: Puff[] = Array.from({ length: PUFFS }, () => ({
    age: 1,
    life: 0,
    at: new Vector3(),
    velocity: new Vector3(),
    tone: new Color(),
    size: 0,
    alpha: 0,
  }));
  const normal = new Vector3();
  let nextDrop = 0;
  let nextPuff = 0;

  return {
    object: [dropMesh, puffMesh],
    drop(at, velocity, tone, size, stain = 0, glow = 0) {
      const drop = pool[nextDrop]!;
      nextDrop = (nextDrop + 1) % DROPS;
      drop.life = 2.2;
      drop.at.copy(at);
      drop.velocity.copy(velocity);
      drop.tone.copy(tone);
      drop.size = size;
      drop.stain = stain;
      drop.glow = glow;
    },
    puff(at, velocity, tone, size, life, alpha) {
      const puff = clouds[nextPuff]!;
      nextPuff = (nextPuff + 1) % PUFFS;
      puff.age = 0;
      puff.life = life;
      puff.at.copy(at);
      puff.velocity.copy(velocity);
      puff.tone.copy(tone);
      puff.size = size;
      puff.alpha = alpha;
    },
    update(dt) {
      let n = 0;
      const { offset, speed, tone, look } = drops.data;
      for (const drop of pool) {
        if (drop.life <= 0) continue;
        drop.life -= dt;
        drop.velocity.y -= GRAVITY * dt;
        drop.velocity.multiplyScalar(1 - 0.35 * dt);
        drop.at.addScaledVector(drop.velocity, dt);
        const surface = stage.hit(drop.at, normal);
        if (surface || drop.life <= 0) {
          drop.life = 0;
          if (surface && drop.stain > 0) {
            stains.add(
              drop.at,
              normal,
              surface,
              drop.velocity,
              drop.stain * (0.8 + random() * 0.4),
              drop.tone,
            );
            landed(drop.stain);
          }
          continue;
        }
        offset.setXYZ(n, drop.at.x, drop.at.y, drop.at.z);
        speed.setXYZ(n, drop.velocity.x, drop.velocity.y, drop.velocity.z);
        tone.setXYZ(n, drop.tone.r, drop.tone.g, drop.tone.b);
        look.setXY(n, drop.size * Math.min(1, drop.life * 3), drop.glow);
        n++;
      }
      drops.geometry.instanceCount = n;
      dropMesh.visible = n > 0;
      for (const attribute of Object.values(drops.data)) attribute.needsUpdate = n > 0;
      let m = 0;
      let i = 0;
      for (const puff of clouds) {
        i++;
        if (puff.age >= puff.life) continue;
        puff.age += dt;
        const k = Math.min(1, puff.age / puff.life);
        puff.velocity.multiplyScalar(1 - 3 * dt);
        puff.at.addScaledVector(puff.velocity, dt);
        puffs.data.offset.setXYZ(m, puff.at.x, puff.at.y, puff.at.z);
        puffs.data.tone.setXYZ(m, puff.tone.r, puff.tone.g, puff.tone.b);
        puffs.data.look.setXYZ(
          m,
          puff.size * (1 + 1.8 * k),
          puff.alpha * (1 - k) * (1 - k),
          i * 0.137,
        );
        m++;
      }
      puffs.geometry.instanceCount = m;
      puffMesh.visible = m > 0;
      for (const attribute of Object.values(puffs.data)) attribute.needsUpdate = m > 0;
    },
    clear() {
      for (const drop of pool) drop.life = 0;
      for (const puff of clouds) puff.age = puff.life = 0;
      drops.geometry.instanceCount = puffs.geometry.instanceCount = 0;
      dropMesh.visible = puffMesh.visible = false;
    },
  };
}
