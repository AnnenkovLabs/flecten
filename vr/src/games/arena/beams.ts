// Tall soft beams standing behind the firs on both sides, sweeping slowly. All in the shader, one draw.
import {
  AdditiveBlending,
  Float32BufferAttribute,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  ShaderMaterial,
} from "three";
import { FINISH } from "../../room/glsl";
import { ground } from "./land";
import { GLSL, type Shared } from "./shared";

const EACH = 6;

export function createBeams(shared: Shared): Mesh {
  const geometry = new InstancedBufferGeometry();
  geometry.setAttribute(
    "position",
    new Float32BufferAttribute([-1, 0, 0, 1, 0, 0, 1, 1, 0, -1, 1, 0], 3),
  );
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  const foot = new Float32Array(EACH * 2 * 4);
  for (let i = 0; i < EACH * 2; i++) {
    const side = i < EACH ? -1 : 1;
    const k = i % EACH;
    const x = side * (8.5 + (k % 3) * 3.2 + k * 0.6);
    const z = -11 - k * 8.5;
    foot.set([x, ground(x, z), z, k], i * 4);
  }
  geometry.setAttribute("foot", new InstancedBufferAttribute(foot, 4));
  geometry.instanceCount = EACH * 2;
  const material = new ShaderMaterial({
    uniforms: { ...shared },
    transparent: true,
    depthWrite: false,
    side: 2,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec4 foot;
      uniform vec2 sides;
      uniform float sweep, narrow;
      varying vec2 vAt;
      varying vec3 vTone;
      ${GLSL}
      void main() {
        float side = sign(foot.x);
        float level = side < 0.0 ? sides.x : sides.y;
        // Leaning out and back in, each a little behind the one before.
        float lean = side * (0.1 + 0.34 * sin(sweep + foot.w * 0.8) * (1.0 - 0.6 * narrow));
        vec3 axis = vec3(sin(lean), cos(lean), 0.0);
        vec3 from = (modelMatrix * vec4(foot.xyz, 1.0)).xyz;
        vec3 at = from + axis * position.y * 30.0;
        vec3 across = normalize(cross(axis, cameraPosition - at));
        at += across * position.x * mix(0.3, 1.5, position.y) * (1.0 - 0.65 * narrow);
        vAt = vec2(position.x, position.y);
        vTone = (side < 0.0 ? IRIS : AMBER) * level;
        gl_Position = level > 0.01 ? projectionMatrix * viewMatrix * vec4(at, 1.0) : vec4(2.0, 2.0, 2.0, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec2 vAt;
      varying vec3 vTone;
      void main() {
        float x = vAt.x;
        float soft = max(0.0, exp(-x * x * 5.0) - 0.0067) + 0.5 * exp(-x * x * 60.0);
        float along = smoothstep(0.0, 0.12, vAt.y) * pow(1.0 - vAt.y, 1.3);
        gl_FragColor = vec4(vTone * soft * along * 0.6, 1.0);
        ${FINISH}
      }`,
  });
  const mesh = new Mesh(geometry, material);
  mesh.frustumCulled = false;
  return mesh;
}
