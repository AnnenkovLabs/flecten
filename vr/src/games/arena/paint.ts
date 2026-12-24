// Flat-coloured solids for the night: moonlight is painted into the vertices, haze is added by distance.
import {
  BufferGeometry,
  Color,
  Float32BufferAttribute,
  Mesh,
  ShaderMaterial,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { FINISH } from "../../room/glsl";
import { GLOW_GLSL, GLSL, type Shared } from "./shared";

/** Towards the faint light that models the snow. */
const MOON = new Vector3(0.55, 0.62, 0.3).normalize();

/**
 * Bakes light into `geometry`: `colour` under the moon and the blue of the sky, or as it is when it
 * shines by itself (`glow` 1). The result carries only position, color and glow.
 */
export function painted(source: BufferGeometry, colour: number, glow = 0): BufferGeometry {
  // Shared vertices are lit smoothly; boxes and prisms keep their edges, having none.
  source.computeVertexNormals();
  const geometry = source.index ? source.toNonIndexed() : source;
  const normal = geometry.getAttribute("normal");
  const base = new Color(colour);
  const tone = new Color();
  const n = new Vector3();
  const colours: number[] = [];
  for (let i = 0; i < normal.count; i++) {
    n.fromBufferAttribute(normal, i);
    tone.copy(base);
    if (!glow) {
      const moon = Math.max(0, n.dot(MOON));
      const sky = 0.3 + 0.2 * n.y;
      tone.r *= sky * 0.62 + moon * 0.6;
      tone.g *= sky * 0.8 + moon * 0.72;
      tone.b *= sky * 1.35 + moon * 0.95;
    }
    colours.push(tone.r, tone.g, tone.b);
  }
  const out = new BufferGeometry();
  out.setAttribute("position", geometry.getAttribute("position"));
  out.setAttribute("color", new Float32BufferAttribute(colours, 3));
  out.setAttribute("glow", new Float32BufferAttribute(new Array(normal.count).fill(glow), 1));
  return out;
}

/** One draw call for all the parts. `near` answers hits with light on the ground. */
export function solid(shared: Shared, parts: BufferGeometry[], near = false): Mesh {
  const material = new ShaderMaterial({
    uniforms: { ...shared },
    vertexColors: true,
    defines: near ? { NEAR: "" } : {},
    vertexShader: /* glsl */ `
      attribute float glow;
      varying vec3 vColor, vWorld;
      varying float vGlow;
      void main() {
        vColor = color;
        vGlow = glow;
        vec4 world = modelMatrix * vec4(position, 1.0);
        vWorld = world.xyz;
        gl_Position = projectionMatrix * viewMatrix * world;
      }`,
    fragmentShader: /* glsl */ `
      uniform float light, time;
      uniform vec3 wash[2];
      varying vec3 vColor, vWorld;
      varying float vGlow;
      ${GLSL}
      #ifdef NEAR
        ${GLOW_GLSL}
      #endif
      void main() {
        float d = distance(vWorld, cameraPosition);
        vec3 c;
        if (vGlow > 0.5) {
          // Windows: a candle flickers behind some.
          float flicker = 0.9 + 0.1 * sin(time * 2.3 + vWorld.x * 7.0 + vWorld.z * 3.0);
          c = mix(vColor * flicker * 0.4, HAZE, 0.3 * (1.0 - exp(-d * 0.02)));
        } else {
          // Night snow: nearly black until a lamp lies on it.
          vec3 lamps = wash[vWorld.x > 0.0 ? 1 : 0] * exp(-max(abs(vWorld.x) - 2.0, 0.0) * 0.14);
          c = vColor * (vec3(0.055, 0.062, 0.085) + lamps * 1.1);
          #ifdef NEAR
            c += struck(vWorld.xz) * 0.7;
          #endif
          c = misted(c, d);
        }
        gl_FragColor = vec4(c * light, 1.0);
        ${FINISH}
      }`,
  });
  const mesh = new Mesh(mergeGeometries(parts)!, material);
  mesh.frustumCulled = false;
  return mesh;
}
