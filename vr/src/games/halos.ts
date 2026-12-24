// Soft lights that face the person, all in one draw call: glows, rings and garland bulbs.
import {
  AdditiveBlending,
  BufferAttribute,
  type Color,
  DynamicDrawUsage,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  ShaderMaterial,
  type Vector3,
} from "three";
import { FINISH } from "../room/glsl";

export const GLOW = 0;
/** A thin ring; `amount` 0 to 1 is how much of it is drawn. */
export const RING = 1;
/** A hot small core in a halo. */
export const BULB = 2;

export interface Halos {
  object: Mesh;
  /** A new frame of lights. */
  start(): void;
  add(
    at: Vector3,
    radius: number,
    tone: Color,
    alpha: number,
    kind?: number,
    amount?: number,
  ): void;
  end(): void;
}

export function createHalos(max: number): Halos {
  const geometry = new InstancedBufferGeometry();
  geometry.setAttribute(
    "position",
    new BufferAttribute(new Float32Array([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0]), 3),
  );
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  const data = (size: number) =>
    new InstancedBufferAttribute(new Float32Array(max * size), size).setUsage(DynamicDrawUsage);
  const place = data(4);
  const look = data(4);
  const shape = data(2);
  geometry.setAttribute("place", place);
  geometry.setAttribute("look", look);
  geometry.setAttribute("shape", shape);
  geometry.instanceCount = 0;
  const object = new Mesh(
    geometry,
    new ShaderMaterial({
      transparent: true,
      depthWrite: false,
      blending: AdditiveBlending,
      vertexShader: /* glsl */ `
        attribute vec4 place, look;
        attribute vec2 shape;
        varying vec2 v, vShape;
        varying vec4 vLook;
        void main() {
          v = position.xy;
          vLook = look;
          vShape = shape;
          vec4 view = modelViewMatrix * vec4(place.xyz, 1.0);
          view.xy += position.xy * place.w;
          gl_Position = projectionMatrix * view;
        }`,
      fragmentShader: /* glsl */ `
        varying vec2 v, vShape;
        varying vec4 vLook;
        void main() {
          float d = length(v);
          if (d > 1.0) discard;
          vec3 col = vLook.rgb;
          float a;
          if (vShape.x < 0.5) {
            a = (1.0 - d) * (1.0 - d);
          } else if (vShape.x < 1.5) {
            float turn = fract(atan(v.x, v.y) / 6.2832);
            float band = (d - 0.86) / 0.06;
            a = exp(-band * band) * step(turn, vShape.y) + exp(-band * band * 0.12) * 0.12;
          } else {
            float core = 1.0 - smoothstep(0.26, 0.4, d);
            a = core + (1.0 - d) * (1.0 - d) * 0.45;
            col += core * 0.45;
          }
          gl_FragColor = vec4(col, a * vLook.a);
          ${FINISH}
        }`,
    }),
  );
  object.frustumCulled = false;
  object.renderOrder = 1;
  let count = 0;
  return {
    object,
    start: () => (count = 0),
    add(at, radius, tone, alpha, kind = GLOW, amount = 1) {
      if (count >= max || alpha <= 0.004 || radius <= 0) return;
      place.setXYZW(count, at.x, at.y, at.z, radius);
      look.setXYZW(count, tone.r, tone.g, tone.b, alpha);
      shape.setXY(count, kind, amount);
      count++;
    },
    end() {
      geometry.instanceCount = count;
      object.visible = count > 0;
      place.needsUpdate = look.needsUpdate = shape.needsUpdate = true;
    },
  };
}
