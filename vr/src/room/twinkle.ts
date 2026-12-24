/** Fairy lights on the tree and the mantel: a hot bead and its halo in one point, breathing in turns. */
import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  Color,
  Points,
  ShaderMaterial,
  Vector3,
} from "three";
import { FIREPLACE, onHearth } from "./layout";
import { type TreeSpot, treeLights } from "./tree-shape";

function mantelLights(): TreeSpot[] {
  const half = FIREPLACE.width / 2;
  return Array.from({ length: 19 }, (_, i) => {
    const dx = -half + (i / 18) * half * 2;
    const sag = -Math.abs(Math.sin((dx / half) * Math.PI * 1.5)) * 0.045;
    return {
      at: new Vector3(
        ...onHearth(
          dx,
          FIREPLACE.mantel - 0.03 + sag + Math.sin(i * 2.7) * 0.018,
          FIREPLACE.depth + 0.245,
        ),
      ),
      color: new Color(i % 5 === 2 ? 0xc9b0ff : 0xffc06a),
      group: i % 4,
    };
  });
}

export function createTwinkle(time: { value: number }): Points {
  const spots = [...treeLights(), ...mantelLights()];
  const position = new Float32Array(spots.length * 3);
  const color = new Float32Array(spots.length * 3);
  const phase = new Float32Array(spots.length);
  spots.forEach((spot, i) => {
    position.set([spot.at.x, spot.at.y, spot.at.z], i * 3);
    color.set([spot.color.r, spot.color.g, spot.color.b], i * 3);
    phase[i] = spot.group;
  });
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(position, 3));
  geometry.setAttribute("color", new BufferAttribute(color, 3));
  geometry.setAttribute("phase", new BufferAttribute(phase, 1));
  const material = new ShaderMaterial({
    uniforms: { time },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec3 color;
      attribute float phase;
      uniform float time;
      varying vec3 tint;
      varying float bright;
      void main() {
        bright = 0.32 + 0.68 * smoothstep(-0.55, 0.75, sin(time * 0.85 - phase * 1.5708));
        tint = color;
        vec4 view = modelViewMatrix * vec4(position, 1.0);
        view.xyz -= normalize(view.xyz) * 0.035;
        gl_Position = projectionMatrix * view;
        gl_PointSize = 0.058 * projectionMatrix[1][1] * 500.0 / -view.z;
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 tint;
      varying float bright;
      void main() {
        float r = length(gl_PointCoord - 0.5) * 2.0;
        float bead = smoothstep(0.26, 0.12, r);
        float halo = max(0.0, 1.0 - r);
        vec3 c = (tint * (bead * 1.3 + halo * halo * halo * 0.55) + vec3(0.6, 0.55, 0.45) * bead * bead) * bright;
        gl_FragColor = vec4(c, 1.0);
        #include <colorspace_fragment>
      }`,
  });
  return new Points(geometry, material);
}
