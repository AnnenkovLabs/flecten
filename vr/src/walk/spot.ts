/** The pools of warm wool light on the floor where a laser points, one per hand. One draw call. */
import {
  BufferAttribute,
  BufferGeometry,
  Color,
  CustomBlending,
  Mesh,
  OneFactor,
  OneMinusSrcAlphaFactor,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";
import type { Place } from "./obstacles";

/** Just over the rug and its shadow. */
const HEIGHT = 0.019;
const RADIUS = 0.23;

export function createSpots(): {
  object: Mesh;
  /** `places` are the lit floor points of this frame, at most two. */
  update(dt: number, places: readonly Place[], count: number): void;
} {
  // x and z on the floor, y how lit.
  const at = [new Vector3(), new Vector3()];
  const corners: number[] = [];
  const index: number[] = [];
  for (let i = 0; i < 2; i++) {
    for (const [x, y] of [
      [-1, -1],
      [-1, 1],
      [1, 1],
      [1, -1],
    ])
      corners.push(x!, y!, i);
    const first = i * 4;
    index.push(first, first + 1, first + 2, first, first + 2, first + 3);
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(corners), 3));
  geometry.setIndex(index);
  const object = new Mesh(
    geometry,
    new ShaderMaterial({
      transparent: true,
      depthWrite: false,
      blending: CustomBlending,
      blendSrc: OneFactor,
      blendDst: OneMinusSrcAlphaFactor,
      uniforms: {
        at: { value: at },
        cream: { value: new Color(0xfff0d6) },
        amber: { value: new Color(0xe8a45c) },
      },
      vertexShader: /* glsl */ `
        uniform vec3 at[2];
        varying vec3 p;
        void main() {
          vec3 spot = at[int(position.z)];
          p = vec3(position.xy, spot.y);
          float r = ${RADIUS} * step(0.001, spot.y);
          gl_Position = projectionMatrix * viewMatrix *
            vec4(spot.x + position.x * r, ${HEIGHT}, spot.z + position.y * r, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform vec3 cream, amber;
        varying vec3 p;
        void main() {
          float r = length(p.xy);
          float a = atan(p.y, p.x);
          // Loose fibres make the ring wool, the dashes inside it are the running stitch.
          float wool = 1.0 + 0.16 * sin(a * 43.0 + r * 60.0) * sin(a * 17.0 - r * 38.0);
          float ring = exp(-pow((r - 0.7) / 0.11, 2.0)) * wool;
          float halo = exp(-pow((r - 0.7) / 0.24, 2.0)) * smoothstep(1.0, 0.8, r);
          float stitch = exp(-pow((r - 0.45) / 0.028, 2.0)) * smoothstep(-0.2, 0.2, sin(a * 14.0));
          vec3 c = (mix(amber, cream, ring * 0.6) * ring * 0.9 + amber * (halo * 0.3 + stitch * 0.5));
          gl_FragColor = vec4(c * p.z, ring * 0.5 * p.z);
          ${FINISH}
        }`,
    }),
  );
  object.frustumCulled = false;
  object.renderOrder = 20;
  object.visible = false;
  return {
    object,
    update(dt, places, count) {
      for (let i = 0; i < 2; i++) {
        const spot = at[i]!;
        const place = i < count ? places[i] : undefined;
        if (place) {
          spot.x = place.x;
          spot.z = place.z;
        }
        spot.y = Math.max(0, Math.min(1, spot.y + (place ? dt : -dt) / 0.08));
      }
      object.visible = at[0]!.y > 0 || at[1]!.y > 0;
    },
  };
}
