// What a blade of light throws into the air and on the ice: a soft halo round it, a glow over the hand
// that holds it, and its coloured reflection below. Both hands, one draw.
import {
  AdditiveBlending,
  BufferGeometry,
  type Color,
  Float32BufferAttribute,
  Mesh,
  ShaderMaterial,
  Vector2,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";

export interface SwordLight {
  object: Mesh;
  /** The lit edge of one hand now; `power` 0 puts it out. */
  set(hand: number, base: Vector3, tip: Vector3, power: number): void;
}

/** 0 halo round the blade, 1 reflection on the ice, 2 glow round the hand. */
const KINDS = 3;

export function createSwordLight(tones: readonly Color[]): SwordLight {
  const geometry = new BufferGeometry();
  const corner: number[] = [];
  const index: number[] = [];
  for (let hand = 0; hand < 2; hand++)
    for (let kind = 0; kind < KINDS; kind++) {
      const at = corner.length / 4;
      for (const [x, y] of [
        [-1, 0],
        [1, 0],
        [1, 1],
        [-1, 1],
      ] as const)
        corner.push(x, y, hand, kind);
      index.push(at, at + 1, at + 2, at, at + 2, at + 3);
    }
  geometry.setAttribute("corner", new Float32BufferAttribute(corner, 4));
  geometry.setAttribute("position", new Float32BufferAttribute(new Float32Array(24 * 3), 3));
  geometry.setIndex(index);
  const bases = [new Vector3(), new Vector3()];
  const tips = [new Vector3(), new Vector3()];
  const power = new Vector2();
  const material = new ShaderMaterial({
    uniforms: {
      bases: { value: bases },
      tips: { value: tips },
      power: { value: power },
      tones: { value: tones },
    },
    transparent: true,
    depthWrite: false,
    side: 2,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec4 corner;
      uniform vec3 bases[2], tips[2], tones[2];
      uniform vec2 power;
      varying vec3 vTone;
      varying vec2 vAt;
      varying float vLong, vKind;
      void main() {
        int hand = int(corner.z);
        vKind = corner.w;
        vec3 base = bases[hand], tip = tips[hand];
        float strength = hand == 0 ? power.x : power.y;
        vec3 axis = tip - base;
        float wide = 0.058;
        float spare = wide;
        if (vKind > 1.5) {
          axis = normalize(axis);
          base -= axis * 0.07;
          axis *= 0.001;
          wide = spare = 0.17;
        }
        if (vKind > 0.5 && vKind < 1.5) {
          strength *= 0.6 * exp(-max(0.0, (base.y + tip.y) * 0.5) * 0.9);
          base.y = tip.y = 0.008;
          axis = tip - base;
          wide = spare = 0.16;
        }
        float span = length(axis);
        vec3 dir = axis / max(span, 0.0001);
        vec3 eye = cameraPosition - (base + axis * 0.5);
        vec3 across = vKind > 0.5 && vKind < 1.5 ? vec3(-dir.z, 0.0, dir.x) : cross(dir, eye);
        across = normalize(across + vec3(0.00001, 0.0, 0.0));
        float along = mix(-spare, span + spare, corner.y);
        vec3 at = base + dir * along + across * corner.x * wide;
        // Seen end on, the glow round the hand still has to have a height.
        vAt = vec2(along, corner.x * wide);
        vLong = span;
        vTone = tones[hand] * strength;
        gl_Position = strength > 0.0 ? projectionMatrix * viewMatrix * vec4(at, 1.0) : vec4(2.0, 2.0, 2.0, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vTone;
      varying vec2 vAt;
      varying float vLong, vKind;
      void main() {
        float past = max(0.0, max(-vAt.x, vAt.x - vLong));
        float d = length(vec2(past, vAt.y));
        float reach = vKind > 1.5 ? 0.17 : vKind > 0.5 ? 0.16 : 0.058;
        float soft = max(0.0, 1.0 - d / reach);
        float a;
        if (vKind > 1.5) a = soft * soft * soft * 0.5;
        else if (vKind > 0.5) a = soft * soft * 0.55;
        // A tight bloom against the body and a wide one that dies away to nothing.
        else a = exp(-max(d - 0.017, 0.0) * 130.0) * 0.55 * soft + soft * soft * 0.35;
        gl_FragColor = vec4(vTone * a, 1.0);
        ${FINISH}
      }`,
  });
  const object = new Mesh(geometry, material);
  object.frustumCulled = false;
  return {
    object,
    set(hand, base, tip, strength) {
      bases[hand]!.copy(base);
      tips[hand]!.copy(tip);
      power.setComponent(hand, strength);
    },
  };
}
