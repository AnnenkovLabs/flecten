// Snow in the air: it falls in the calm parts and streams past the person in the fast ones. All in the shader.
import {
  BufferAttribute,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  ShaderMaterial,
} from "three";
import { seeded } from "../../room/geometry";
import { FINISH } from "../../room/glsl";
import { ARCHES } from "./layout";
import type { Shared } from "./shared";

const FLAKES = 1300;
/** The first ones also fall off the arches at a drop. */
const BURST = 260;

export interface Snow {
  object: Mesh;
  /** `fall` and `stream` metres since the last frame and the speed of the stream, for the streaks. */
  move(dt: number, speed: number): void;
  burst(): void;
}

export function createSnow(shared: Shared): Snow {
  const random = seeded(19);
  const geometry = new InstancedBufferGeometry();
  geometry.setAttribute(
    "position",
    new BufferAttribute(new Float32Array([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 1, 0]), 3),
  );
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  const flake = new Float32Array(FLAKES * 4);
  for (let i = 0; i < FLAKES; i++) flake.set([random(), random(), random(), random()], i * 4);
  geometry.setAttribute("flake", new InstancedBufferAttribute(flake, 4));
  geometry.instanceCount = FLAKES;

  const own = {
    fallen: { value: 0 },
    streamed: { value: 0 },
    speed: { value: 0 },
    burstAge: { value: 9 },
  };
  const material = new ShaderMaterial({
    uniforms: { ...shared, ...own },
    transparent: true,
    depthWrite: false,
    side: 2,
    defines: { BURST },
    vertexShader: /* glsl */ `
      attribute vec4 flake;
      uniform float fallen, streamed, speed, burstAge, time, light;
      uniform vec3 high;
      varying vec2 vAt;
      varying vec4 vTone;
      void main() {
        float kind = flake.w;
        vec3 p;
        vec3 velocity = vec3(0.0, -0.45, speed);
        float size = 0.009 + 0.012 * kind * kind;
        float alpha = 0.9;
        if (gl_InstanceID < BURST && burstAge < 1.8) {
          // Shaken off the tops of the near arches, then down.
          float over = floor(flake.x * 5.0);
          vec3 from = vec3((fract(flake.x * 5.0) - 0.5) * 3.0, ${(ARCHES.y + ARCHES.radius * 0.9).toFixed(2)}, ${ARCHES.first.toFixed(2)} - over * ${ARCHES.every.toFixed(2)});
          vec3 way = vec3(flake.y - 0.5, 0.4 + flake.z, fract(flake.z * 7.3) - 0.5) * vec3(1.9, 1.7, 1.9);
          float t = burstAge * (0.8 + 0.4 * kind);
          p = from + way * (1.0 - exp(-t * 2.4)) / 2.4 * 2.0;
          p.y -= 0.55 * t * t;
          velocity = way * exp(-t * 2.4);
          alpha = 1.0 - smoothstep(1.0, 1.8, burstAge);
          size *= 1.6;
        } else {
          p.x = (flake.x - 0.5) * 13.0 + sin(time * 0.7 + flake.w * 30.0) * 0.14;
          p.y = mod(flake.y * 5.0 - fallen * (0.65 + 0.7 * kind), 5.0) - 0.3;
          p.z = mod(flake.z * 21.0 + streamed * (0.8 + 0.4 * kind), 21.0) - 17.0;
          // It comes out of the far dark and is gone before it reaches the eyes.
          alpha *= smoothstep(-17.0, -12.0, p.z) * (1.0 - smoothstep(1.5, 4.0, p.z));
        }
        vec3 world = (modelMatrix * vec4(p, 1.0)).xyz;
        vec3 eye = cameraPosition - world;
        float near = length(eye);
        alpha *= smoothstep(0.55, 1.3, near);
        vec3 tail = velocity * 0.028;
        vec3 along = length(tail) > size * 1.5 ? tail : vec3(0.0, size * 1.5, 0.0);
        vec3 side = normalize(cross(along, eye)) * size;
        vec3 ahead = normalize(cross(eye, side)) * size * 0.5;
        vec3 at = world + side * position.x + mix(ahead, -along - ahead, position.y);
        vAt = vec2(position.x, position.y * 2.0 - 1.0);
        float stretched = min(1.0, size * 3.0 / max(length(along), 0.0001));
        vTone = vec4(mix(vec3(0.6, 0.72, 1.0), high, step(0.75, kind) * 0.6), alpha * (0.35 + 0.65 * stretched) * 0.3 * light);
        gl_Position = projectionMatrix * viewMatrix * vec4(at, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec2 vAt;
      varying vec4 vTone;
      void main() {
        float a = max(0.0, 1.0 - dot(vAt, vAt)) * vTone.a;
        if (a < 0.02) discard;
        gl_FragColor = vec4(vTone.rgb, a);
        ${FINISH}
      }`,
  });
  const object = new Mesh(geometry, material);
  object.frustumCulled = false;
  return {
    object,
    move(dt, speed) {
      own.speed.value = speed;
      own.fallen.value = (own.fallen.value + dt * 0.32) % 100;
      own.streamed.value = (own.streamed.value + dt * speed) % 420;
      own.burstAge.value += dt;
    },
    burst() {
      own.burstAge.value = 0;
    },
  };
}
