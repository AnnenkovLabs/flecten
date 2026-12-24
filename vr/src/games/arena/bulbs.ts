// The small warm points: the rim of the deck and the villages far off.
import {
  AdditiveBlending,
  BufferGeometry,
  Float32BufferAttribute,
  Points,
  ShaderMaterial,
  Vector4,
  type WebGLRenderer,
} from "three";
import { seeded } from "../../room/geometry";
import { FINISH } from "../../room/glsl";
import { DECK } from "./deck";
import { ground } from "./land";
import type { Shared } from "./shared";

/** 0 deck rim, 1 a village far off. */
type Kind = 0 | 1;

export function createBulbs(shared: Shared): Points {
  const position: number[] = [];
  const bulb: number[] = [];
  const random = seeded(8);
  const add = (x: number, y: number, z: number, kind: Kind): void => {
    position.push(x, y, z);
    bulb.push(kind, random());
  };
  for (let i = 0; i < 40; i++) {
    const a = (i / 40) * Math.PI * 2;
    add(Math.sin(a) * (DECK + 0.05), 0.012, -Math.cos(a) * (DECK + 0.05), 0);
  }
  // Clusters of pinpricks out in the dark, too far to have walls.
  for (let village = 0; village < 10; village++) {
    const side = village % 2 === 0 ? -1 : 1;
    const x = side * (19 + random() * 25);
    const z = 6 - random() * 82;
    for (let i = 0; i < 6; i++) {
      const px = x + (random() - 0.5) * 7;
      const pz = z + (random() - 0.5) * 7;
      add(px, ground(px, pz) + 0.3 + random() * 0.5, pz, 1);
    }
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
  geometry.setAttribute("bulb", new Float32BufferAttribute(bulb, 2));

  const halfHigh = { value: 900 };
  const material = new ShaderMaterial({
    uniforms: { ...shared, halfHigh },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec2 bulb;
      uniform float halfHigh, light, time;
      uniform vec2 pulse;
      varying vec3 vTone;
      varying float vSharp;
      void main() {
        bool far = bulb.x > 0.5;
        vec3 warm = mix(vec3(1.0, 0.45, 0.1), vec3(1.0, 0.72, 0.38), step(0.66, bulb.y));
        // The rim answers the kick faintly; the villages only twinkle.
        float lit = far ? 0.32 + 0.12 * sin(time * (0.7 + bulb.y) + bulb.y * 40.0) : 0.22 + 0.35 * pulse.y * exp(-pulse.x * 9.0);
        float size = far ? 0.24 : 0.04;
        vec4 view = modelViewMatrix * vec4(position, 1.0);
        float pixels = size * projectionMatrix[1][1] * halfHigh / -view.z;
        // Far bulbs stay a few pixels wide and dim instead, so they never twinkle by accident.
        float fade = min(1.0, pixels / 5.0);
        gl_PointSize = clamp(pixels, 4.0, 48.0);
        gl_Position = projectionMatrix * view;
        vTone = warm * lit * light * (0.35 + 0.65 * fade);
        vSharp = fade;
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vTone;
      varying float vSharp;
      void main() {
        float d = length(gl_PointCoord - 0.5) * 2.0;
        float core = smoothstep(0.34, mix(0.0, 0.24, vSharp), d);
        float halo = exp(-d * d * 4.5) * max(0.0, 1.0 - d * d);
        gl_FragColor = vec4(vTone * (core * 1.25 + halo * 0.34), 1.0);
        ${FINISH}
      }`,
  });
  const points = new Points(geometry, material);
  points.frustumCulled = false;
  const viewport = new Vector4();
  points.onBeforeRender = (renderer: WebGLRenderer) => {
    halfHigh.value = renderer.getCurrentViewport(viewport).w / 2;
  };
  return points;
}
