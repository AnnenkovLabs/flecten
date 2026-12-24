/** The air by the window: motes turning where the moonlight comes in. No sheets: they cut through whoever sits there. */
import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  Points,
  ShaderMaterial,
  Vector3,
} from "three";
import { seeded } from "./geometry";
import { onFarWall, WINDOW } from "./layout";

/** The way the moonlight travels into the room, and how far it reaches. */
const FALL = new Vector3(-0.2, -0.52, 0.83).normalize();
const REACH = 2.1;

export function createMoonbeam(time: { value: number }): Points {
  const [ax, az] = onFarWall(WINDOW.u0 + 0.12);
  const [bx, bz] = onFarWall(WINDOW.u1 - 0.12);
  const left = new Vector3(ax, 0, az);
  const wide = new Vector3(bx - ax, 0, bz - az);

  const random = seeded(29);
  const seeds = new Float32Array(46 * 3);
  for (let i = 0; i < seeds.length; i++) seeds[i] = random();
  const motes = new BufferGeometry();
  motes.setAttribute("position", new BufferAttribute(seeds, 3));
  const drift = new Points(
    motes,
    new ShaderMaterial({
      transparent: true,
      depthWrite: false,
      blending: AdditiveBlending,
      uniforms: {
        time,
        from: { value: left },
        wide: { value: wide },
        fall: { value: FALL.clone().multiplyScalar(REACH) },
      },
      vertexShader: /* glsl */ `
      uniform float time;
      uniform vec3 from, wide, fall;
      varying float shine;
      void main() {
        float along = fract(position.z + time * (0.006 + position.x * 0.008));
        vec3 p = from + wide * position.x + fall * along;
        p.y += ${WINDOW.y0.toFixed(2)} + position.y * ${(WINDOW.y1 - WINDOW.y0).toFixed(2)} + sin(time * 0.3 + position.x * 40.0) * 0.03;
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        gl_PointSize = clamp((0.003 + position.y * 0.003) * projectionMatrix[1][1] * 500.0 / -view.z, 1.0, 5.0);
        shine = (1.0 - along) * step(0.02, p.y) * (0.4 + 0.6 * sin(time * (0.5 + position.y) + position.x * 50.0));
      }`,
      fragmentShader: /* glsl */ `
      varying float shine;
      void main() {
        float a = smoothstep(0.5, 0.1, length(gl_PointCoord - 0.5));
        gl_FragColor = vec4(vec3(0.55, 0.68, 1.0) * a * max(0.0, shine) * 0.35, 1.0);
        #include <colorspace_fragment>
      }`,
    }),
  );
  drift.frustumCulled = false;
  return drift;
}
