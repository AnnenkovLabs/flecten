import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  Group,
  Mesh,
  Points,
  ShaderMaterial,
  Vector3,
} from "three";
import { createEmbers } from "./embers";
import { createFlames } from "./flames";
import { seeded } from "./geometry";
import { FINISH } from "./glsl";
import { FAR_YAW, FIREPLACE, onHearth } from "./layout";

export interface Fire {
  group: Group;
  /** How strongly it burns this frame, around 1. */
  level: number;
  update(time: number, dt: number, lively: number): void;
  ember(time: number): void;
  flare(): void;
}

const SPARKS = 34;

/** Sparks ride up into the flue; the last points are the one ember that leaps out and its trail. */
function sparks(time: { value: number }, popped: { value: number }): Points {
  const random = seeded(77);
  const count = SPARKS + 6;
  const data = new Float32Array(count * 3);
  const trail = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    data.set([random(), random(), random()], i * 3);
    trail[i] = i < SPARKS ? -1 : (i - SPARKS) / 6;
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(data, 3));
  geometry.setAttribute("trail", new BufferAttribute(trail, 1));
  const ahead = new Vector3(Math.sin(FAR_YAW), 0, Math.cos(FAR_YAW));
  const material = new ShaderMaterial({
    uniforms: {
      time,
      popped,
      ahead: { value: ahead },
      mouth: { value: new Vector3(...onHearth(0, 0.26, FIREPLACE.depth)) },
      hearth: { value: new Vector3(...onHearth(0, FIREPLACE.floor + 0.12, 0.19)) },
    },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute float trail;
      uniform float time, popped;
      uniform vec3 mouth, ahead, hearth;
      varying vec3 tint;
      void main() {
        vec3 p;
        float size;
        if (trail < 0.0) {
          float age = fract(time * (0.22 + position.x * 0.5) + position.y);
          float sway = sin(age * 11.0 + position.x * 20.0 + time) * 0.035 * age + sin(age * 4.0 + position.y * 9.0) * 0.05 * age;
          p = hearth + vec3((position.z - 0.5) * 0.4 * (1.0 - age * 0.5) + sway, age * age * 0.3 + age * 0.34, (position.x - 0.5) * 0.12 - age * 0.05);
          tint = vec3(2.0, 0.75, 0.14) * (1.0 - age) * (0.6 + 0.4 * sin(age * 40.0 + position.x * 60.0)) * step(0.2, position.y);
          size = 0.008 * (1.0 - age * 0.5);
        } else {
          float t = max(0.0, time - popped - trail * 0.07);
          // Out of the fire, down onto the hearth stones, one small hop.
          float fall = min(t, 0.52);
          float y = mouth.y + 1.05 * fall - 2.9 * fall * fall;
          float hop = max(0.0, t - 0.52);
          y = max(0.066, y) + max(0.0, 0.55 * hop - 2.9 * hop * hop);
          float reach = 0.42 * fall + 0.16 * min(hop, 0.19);
          p = vec3(mouth.x, y, mouth.z) + ahead * reach;
          float life = step(0.001, t) * (1.0 - smoothstep(1.3, 2.6, t));
          tint = vec3(1.5, 0.19, 0.1) * life * (1.0 - trail * 0.9) * (0.85 + 0.15 * sin(t * 30.0));
          size = 0.028 * (1.0 - trail * 0.6);
        }
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        gl_PointSize = clamp(size * projectionMatrix[1][1] * 500.0 / -view.z, 1.0, 40.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 tint;
      void main() {
        float a = smoothstep(0.5, 0.05, length(gl_PointCoord - 0.5));
        gl_FragColor = vec4(tint * a, 1.0);
        ${FINISH}
      }`,
  });
  const points = new Points(geometry, material);
  points.frustumCulled = false;
  return points;
}

export function createFire(): Fire {
  const time = { value: 0 };
  const strength = { value: 1 };
  const popped = { value: -10 };
  const group = new Group();
  group.add(createEmbers(time, strength), createFlames(time, strength), sparks(time, popped));
  let flare = 0;
  let calm = 0;
  return {
    group,
    level: 1,
    update(now, dt, lively) {
      time.value = now;
      calm += (lively - calm) * Math.min(1, dt * 1.2);
      flare *= Math.exp(-dt * 0.75);
      const flicker =
        Math.sin(now * 7.3) * 0.5 +
        Math.sin(now * 12.7 + 1.1) * 0.3 +
        Math.sin(now * 23.1 + Math.sin(now * 3.1) * 2) * 0.2;
      this.level = 0.95 + calm * 0.18 + flicker * (0.13 + calm * 0.07) + flare * 0.75;
      strength.value = this.level;
    },
    ember(now) {
      popped.value = now;
      flare = Math.max(flare, 0.18);
    },
    flare() {
      flare = 1;
    },
  };
}
