// A sword in each hand: a blade of light on a wooden grip, its trail, and what it does when it meets things.
import { Group, Mesh, Quaternion, ShaderMaterial, Vector3 } from "three";
import type { Frame, Hand } from "../contracts";
import { FINISH } from "../room/glsl";
import { vivid } from "./arena/shared";
import { type Clash, createPair } from "./clash";
import { createStop, type Resting } from "./ground";
import { HAND_TONE, woodTexture } from "./material";
import { createSwordLight } from "./sword-light";
import { BLADE_LENGTH, swordGeometry } from "./sword-shape";
import { createTrail } from "./sword-trail";

const BASE = 0.085;
/** Degrees the blade is turned from the handle in the fist towards where the controller points. */
export const DEFAULT_TILT = 12;
const MOST_TILT = 45;
/** Degrees a second a pushed thumbstick tilts it. */
const TILT_SPEED = 25;
const TILT_KEY = "flecten.vr.sword.tilt";
/** Seconds a hit keeps the blade swollen and its trail bright. */
const FLARE = 0.1;

const VERTEX = /* glsl */ `
  attribute float blade;
  uniform float reach, flare;
  varying vec3 vNormal, vView, vTone, vAxis;
  varying vec2 vUv;
  varying float vBlade, vAlong;
  void main() {
    vec3 p = position;
    vAlong = p.z;
    if (blade > 0.5 && blade < 1.5) {
      // Seated a little way into the ring.
      p.z = -0.077 + p.z * reach;
      p.xy *= 1.0 + flare * 0.2;
    }
    vec4 at = modelMatrix * vec4(p, 1.0);
    vUv = uv;
    vBlade = blade;
    vTone = color;
    vNormal = mat3(modelMatrix) * normal;
    vAxis = mat3(modelMatrix) * vec3(0.0, 0.0, 1.0);
    vView = cameraPosition - at.xyz;
    gl_Position = projectionMatrix * viewMatrix * at;
  }`;

const FRAGMENT = /* glsl */ `
  uniform sampler2D map;
  uniform vec3 tone;
  uniform float flare, reach;
  varying vec3 vNormal, vView, vTone, vAxis;
  varying vec2 vUv;
  varying float vBlade, vAlong;
  void main() {
    vec3 n = normalize(vNormal), v = normalize(vView);
    float facing = abs(dot(n, v));
    vec3 col;
    if (vBlade > 1.5) {
      col = mix(tone * 1.2, vec3(1.7), 0.35 + 0.5 * facing) * step(0.01, reach);
    } else if (vBlade > 0.5) {
      // Frosted glass lit from inside: white hot through the middle, the hand's colour at the rim.
      // Measured across the blade, so the core stays white when one looks along it.
      vec3 axis = normalize(vAxis);
      float across = abs(dot(n, normalize(v - axis * dot(v, axis) + 0.00001)));
      float core = smoothstep(0.45, 0.95, across);
      col = mix(tone * (0.85 + 0.5 * facing), vec3(1.5, 1.45, 1.42) + tone * 0.3, core);
      col += flare * (tone * 0.5 + 0.2);
    } else {
      vec3 wood = texture2D(map, vUv).rgb * vTone;
      vec3 key = normalize(vec3(0.42, 0.72, 0.55));
      float lit = clamp(dot(n, key) * 0.55 + 0.5, 0.0, 1.0);
      col = wood * mix(vec3(0.03, 0.035, 0.07), vec3(0.28, 0.24, 0.24), lit * lit);
      col += (vTone * 0.2 + 0.02) * pow(1.0 - facing, 3.0);
      // The ring lights the grip and the hand from above.
      float near = step(0.01, reach) * exp(-max(vAlong + 0.08, 0.0) * 22.0);
      col += (wood * 1.6 + 0.06) * tone * near;
    }
    gl_FragColor = vec4(col, 1.0);
    ${FINISH}
  }`;

export interface Sword {
  /** The edge now and a frame ago, in world space. */
  base: Vector3;
  tip: Vector3;
  lastBase: Vector3;
  lastTip: Vector3;
  grip: Vector3;
  turn: Quaternion;
  /** Tip speed in metres per second. */
  speed: number;
  /** Held and fully drawn: only then it cuts. */
  live: boolean;
}

export interface Swords {
  object: Group;
  list: [Sword, Sword];
  /** Where the two edges cross each other and each the ground; they pass through both. */
  clash: Clash;
  resting: [Resting, Resting];
  /** `drawn` 0 is just the grip, 1 the full edge; `length` scales the edge; `origin` is the arena's. */
  update(frame: Frame, drawn: number, length: number, origin?: Vector3): void;
  /** A thumbstick pushed up or down tilts both blades, up raises the tip; the tilt is remembered. */
  tilt(frame: Frame): void;
  /** The edge swells for a moment on impact. */
  flare(hand: number): void;
}

export function createSwords(): Swords {
  const object = new Group();
  const map = woodTexture();
  const tones = [
    vivid(HAND_TONE[0], HAND_TONE[0].clone()),
    vivid(HAND_TONE[1], HAND_TONE[1].clone()),
  ];
  const flares = [0, 0];
  const parts = [0, 1].map((side) => {
    const uniforms = {
      map: { value: map },
      tone: { value: tones[side]! },
      reach: { value: 0 },
      flare: { value: 0 },
    };
    const hand = new Mesh(
      swordGeometry(HAND_TONE[side]!),
      new ShaderMaterial({
        uniforms,
        vertexColors: true,
        vertexShader: VERTEX,
        fragmentShader: FRAGMENT,
      }),
    );
    hand.visible = false;
    hand.frustumCulled = false;
    object.add(hand);
    return { hand, uniforms };
  });
  const sword = (): Sword => ({
    base: new Vector3(),
    tip: new Vector3(),
    lastBase: new Vector3(),
    lastTip: new Vector3(),
    grip: new Vector3(),
    turn: new Quaternion(),
    speed: 0,
    live: false,
  });
  const list: [Sword, Sword] = [sword(), sword()];
  const light = createSwordLight(tones);
  const trail = createTrail(tones);
  object.add(light.object, trail.object);

  const direction = new Vector3();
  const rod = new Vector3();
  const ray = new Vector3();
  const axis = new Vector3();
  const align = new Quaternion();
  const scale = new Vector3();
  const was = [false, false];
  const pair = createPair();
  const stops = [createStop(), createStop()] as const;
  const nowhere = new Vector3();
  let stored: string | null = null;
  try {
    stored = localStorage.getItem(TILT_KEY);
  } catch {}
  const saved = stored === null ? Number.NaN : Number(stored);
  let tilt = saved >= 0 && saved <= MOST_TILT ? saved : DEFAULT_TILT;
  const real = new Vector3();
  const shownBase = new Vector3();
  const shownTip = new Vector3();

  /** The blade continues the handle in the fist, tipped a little towards where the controller points. */
  const pose = (hand: Hand, sword: Sword): void => {
    hand.grip.decompose(sword.grip, sword.turn, scale);
    rod.set(0, 0, -1).applyQuaternion(sword.turn);
    ray.set(0, 0, -1).transformDirection(hand.ray);
    const angle = rod.angleTo(ray);
    if (angle > 0.05) axis.crossVectors(rod, ray).normalize();
    else axis.set(-1, 0, 0).applyQuaternion(sword.turn);
    const pitch = (tilt * Math.PI) / 180;
    align.setFromAxisAngle(axis, angle > 0.05 ? Math.min(pitch, angle) : pitch);
    sword.turn.premultiply(align);
  };

  return {
    object,
    list,
    clash: pair.state,
    resting: [stops[0].state, stops[1].state],
    tilt(frame) {
      let push = 0;
      for (const hand of frame.hands) if (Math.abs(hand.stick.y) > 0.5) push += hand.stick.y;
      if (!push) return;
      // The stick reads positive towards the person: down, which drops the tip.
      const wanted = tilt + Math.max(-1, Math.min(1, push)) * TILT_SPEED * frame.dt;
      tilt = Math.max(0, Math.min(MOST_TILT, wanted));
      try {
        localStorage.setItem(TILT_KEY, tilt.toFixed(1));
      } catch {}
    },
    flare: (hand) => (flares[hand] = 1),
    update(frame, drawn, length, origin = nowhere) {
      for (let s = 0; s < 2; s++) {
        const input = frame.hands[s]!;
        const current = list[s]!;
        current.live = input.active && drawn > 0.95;
        current.lastBase.copy(current.base);
        current.lastTip.copy(current.tip);
        if (input.active) pose(input, current);
        real.set(0, 0, -1).applyQuaternion(current.turn);
        current.base.copy(current.grip).addScaledVector(real, BASE);
        current.tip.copy(current.base).addScaledVector(real, BLADE_LENGTH * length * drawn);
        if (current.live && !was[s]) {
          current.lastBase.copy(current.base);
          current.lastTip.copy(current.tip);
        }
        current.speed = frame.dt > 0 ? current.tip.distanceTo(current.lastTip) / frame.dt : 0;
      }
      pair.update(list[0], list[1], frame.dt);
      stops[0].update(list[0], origin, frame.dt);
      stops[1].update(list[1], origin, frame.dt);
      for (let s = 0; s < 2; s++) {
        const input = frame.hands[s]!;
        const current = list[s]!;
        const { hand, uniforms } = parts[s]!;
        hand.visible = input.active;
        hand.position.copy(current.grip);
        hand.quaternion.copy(current.turn);
        flares[s] = Math.max(0, flares[s]! - frame.dt / FLARE);
        uniforms.reach.value = drawn * length;
        uniforms.flare.value = flares[s]!;
        direction.set(0, 0, -1).applyQuaternion(current.turn);
        shownBase.copy(current.grip).addScaledVector(direction, BASE);
        const full = BLADE_LENGTH * length;
        shownTip.copy(shownBase).addScaledVector(direction, full * drawn);
        light.set(
          s,
          shownBase,
          shownTip,
          input.active && drawn > 0.05 ? drawn + flares[s]! * 0.3 : 0,
        );
        if (current.live && !was[s]) trail.start(s, shownBase, direction);
        was[s] = current.live;
        const strength = current.live ? Math.max(0, Math.min(1, (current.speed - 0.8) / 2)) : 0;
        trail.push(s, shownBase, direction, full, frame.dt, current.speed, strength, flares[s]!);
      }
    },
  };
}
