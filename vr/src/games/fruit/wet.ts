// What the cuts leave on the player's side: the blade stays wet and drips, the biggest cuts put a few drops
// on the glass before the eyes, and a bomb whites it out.
import {
  BufferAttribute,
  BufferGeometry,
  Color,
  DoubleSide,
  DynamicDrawUsage,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  PlaneGeometry,
  ShaderMaterial,
  Vector3,
} from "three";
import type { Frame } from "../../contracts";
import { FINISH } from "../../room/glsl";
import type { Swords } from "../blade";
import { seeded } from "../random";
import type { Juice } from "./juice";
import { noiseTexture } from "./noise";

/** Seconds the blade stays wet. */
const WET = 2;
const DROPS = 3;
/** Seconds a drop on the glass takes to slide off. */
const SLIDE = 1;
/** Never brighter than this, so the dark-adapted eye is spared. */
const FLASH = 0.6;

export interface Wet {
  object: Group;
  /** The blade of this hand has just been through something of this colour. */
  blade(hand: number, tone: Color): void;
  visor(tone: Color): void;
  flash(): void;
  update(frame: Frame, dt: number): void;
  clear(): void;
}

export function createWet(swords: Swords, juice: Juice): Wet {
  const random = seeded(53);
  const object = new Group();
  const position = new BufferAttribute(new Float32Array(2 * 4 * 3), 3).setUsage(DynamicDrawUsage);
  const tone = new BufferAttribute(new Float32Array(2 * 4 * 3), 3).setUsage(DynamicDrawUsage);
  /** Along, across, how wet. */
  const look = new BufferAttribute(new Float32Array(2 * 4 * 3), 3).setUsage(DynamicDrawUsage);
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", position);
  geometry.setAttribute("tone", tone);
  geometry.setAttribute("look", look);
  geometry.setIndex([0, 1, 2, 1, 3, 2, 4, 5, 6, 5, 7, 6]);
  const film = new Mesh(
    geometry,
    new ShaderMaterial({
      uniforms: { noise: { value: noiseTexture() } },
      transparent: true,
      depthWrite: false,
      side: DoubleSide,
      vertexShader: /* glsl */ `
        attribute vec3 tone, look;
        varying vec3 vTone, vLook;
        void main() {
          vTone = tone;
          vLook = look;
          gl_Position = projectionMatrix * viewMatrix * vec4(position, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform sampler2D noise;
        varying vec3 vTone, vLook;
        void main() {
          float u = vLook.x, v = vLook.y, wet = vLook.z;
          vec4 n = texture2D(noise, vec2(u * 2.2, v * 0.09 + 0.3));
          float patchy = smoothstep(0.3, 0.55, n.g * 0.7 + n.r * 0.5 - (1.0 - wet) * 0.45);
          float a = patchy * (1.0 - v * v) * wet * 0.85;
          if (a <= 0.01) discard;
          vec3 c = vTone * (0.7 + 0.5 * n.r) + smoothstep(0.25, 0.0, abs(v - 0.35)) * 0.35;
          gl_FragColor = vec4(c, a);
          ${FINISH}
        }`,
    }),
  );
  film.frustumCulled = false;
  film.visible = false;
  object.add(film);

  // In front of the eyes: a glass for drops and the flash, placed with the head every frame.
  const head = new Group();
  object.add(head);
  // The drops are one draw: each carries its colour and how much of it is left.
  const beads = new PlaneGeometry(1, 2.4);
  const bead = new InstancedBufferAttribute(new Float32Array(DROPS * 4), 4).setUsage(
    DynamicDrawUsage,
  );
  beads.setAttribute("bead", bead);
  const glass = new InstancedMesh(
    beads,
    new ShaderMaterial({
      transparent: true,
      depthTest: false,
      depthWrite: false,
      vertexShader: /* glsl */ `
        attribute vec4 bead;
        varying vec4 vBead;
        varying vec2 v;
        void main() {
          v = uv * 2.0 - 1.0;
          vBead = bead;
          gl_Position = projectionMatrix * modelViewMatrix * instanceMatrix * vec4(position, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        varying vec4 vBead;
        varying vec2 v;
        void main() {
          vec3 tone = vBead.rgb;
          // A lopsided bead with a tail above it where it has slid from.
          vec2 p = v * vec2(1.0, 2.4) + vec2(0.0, 1.2);
          float bead = 1.0 - length(p * vec2(1.0, 0.9 + 0.2 * p.x)) + 0.07 * sin(atan(p.y, p.x) * 3.0 + tone.r * 9.0);
          float tail = v.y > -0.5 ? 0.42 * (1.0 - (v.y + 0.5) / 1.5) - abs(v.x + 0.08 * sin(v.y * 5.0)) : -1.0;
          float inside = max(bead, tail);
          if (inside <= 0.0) discard;
          float rim = smoothstep(0.35, 0.0, inside);
          vec3 c = tone * (0.75 + 0.7 * rim);
          c += smoothstep(0.35, 0.1, length(p - vec2(-0.3, 0.35))) * 0.9;
          gl_FragColor = vec4(c, vBead.a * smoothstep(0.0, 0.06, inside) * (0.62 + 0.3 * rim));
          ${FINISH}
        }`,
    }),
    DROPS,
  );
  glass.frustumCulled = false;
  glass.visible = false;
  glass.renderOrder = 9;
  head.add(glass);
  const drops = Array.from({ length: DROPS }, () => ({
    age: SLIDE,
    x: 0,
    y: 0,
    size: 0,
    tone: new Color(),
  }));
  const matrix = new Matrix4();
  const white = new Mesh(
    new PlaneGeometry(2, 2),
    new MeshBasicMaterial({
      color: 0xffffff,
      transparent: true,
      depthTest: false,
      depthWrite: false,
      toneMapped: false,
    }),
  );
  white.position.z = -0.2;
  white.renderOrder = 10;
  white.visible = false;
  head.add(white);

  const hands = [0, 1].map(() => ({ wet: 0, tone: new Color(), drip: 0 }));
  const along = new Vector3();
  const side = new Vector3();
  const point = new Vector3();
  const fall = new Vector3();

  return {
    object,
    blade(hand, colour) {
      const state = hands[hand]!;
      state.wet = 1;
      state.tone.copy(colour);
    },
    visor(colour) {
      for (const drop of drops) {
        if (drop.age < SLIDE) continue;
        // Only at the edge of the view.
        drop.x = (random() < 0.5 ? -1 : 1) * (0.085 + random() * 0.065);
        drop.y = -0.02 + random() * 0.11;
        drop.age = -random() * 0.06;
        drop.tone.copy(colour);
        drop.size = 0.01 + random() * 0.011;
      }
    },
    flash() {
      white.visible = true;
      white.material.opacity = FLASH;
    },
    update(frame, dt) {
      let any = false;
      for (let h = 0; h < 2; h++) {
        const state = hands[h]!;
        const sword = swords.list[h]!;
        state.wet = sword.live ? Math.max(0, state.wet - frame.dt / WET) : 0;
        any ||= state.wet > 0;
        along.subVectors(sword.tip, sword.base);
        side
          .copy(sword.base)
          .add(sword.tip)
          .multiplyScalar(0.5)
          .sub(frame.head.position)
          .cross(along)
          .normalize();
        for (let i = 0; i < 4; i++) {
          const end = i >> 1;
          const edge = i & 1 ? 1 : -1;
          point.copy(sword.base).addScaledVector(along, end ? 1 : 0.06);
          point.addScaledVector(side, edge * 0.019);
          const at = h * 4 + i;
          position.setXYZ(at, point.x, point.y, point.z);
          tone.setXYZ(at, state.tone.r, state.tone.g, state.tone.b);
          look.setXYZ(at, end, edge, Math.min(1, state.wet * 1.4));
        }
        state.drip -= dt;
        if (state.wet > 0.15 && state.drip <= 0) {
          state.drip = 0.07 + random() * 0.12;
          point.copy(sword.base).addScaledVector(along, 0.3 + random() * 0.7);
          fall.subVectors(sword.tip, sword.lastTip).multiplyScalar(dt > 0 ? 0.25 / dt : 0);
          juice.drop(
            point,
            fall.clampLength(0, 2),
            state.tone,
            0.0036 + random() * 0.003,
            random() < 0.3 ? 0.025 : 0,
          );
        }
      }
      film.visible = any;
      if (any) position.needsUpdate = tone.needsUpdate = look.needsUpdate = true;
      head.position.copy(frame.head.position);
      head.quaternion.copy(frame.head.quaternion);
      let shown = false;
      for (const [i, drop] of drops.entries()) {
        if (drop.age < SLIDE) drop.age += frame.dt;
        const k = Math.max(0, drop.age / SLIDE);
        const on = drop.age > 0 && k < 1;
        shown ||= on;
        matrix
          .makeScale(drop.size, drop.size, drop.size)
          .setPosition(drop.x, drop.y - 0.035 * k * k, -0.25);
        if (!on) matrix.makeScale(0, 0, 0);
        glass.setMatrixAt(i, matrix);
        const { r, g, b } = drop.tone;
        bead.setXYZW(i, r, g, b, Math.min(1, (1 - k) * 2.5));
      }
      glass.visible = shown;
      if (shown) glass.instanceMatrix.needsUpdate = bead.needsUpdate = true;
      if (white.visible) {
        white.material.opacity -= frame.dt * 1.8;
        white.visible = white.material.opacity > 0;
      }
    },
    clear() {
      for (const state of hands) state.wet = 0;
      for (const drop of drops) drop.age = SLIDE;
      glass.visible = film.visible = white.visible = false;
    },
  };
}
