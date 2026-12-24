import {
  BufferAttribute,
  BufferGeometry,
  Points,
  ShaderMaterial,
  Vector4,
  type WebGLRenderer,
} from "three";
import { seeded } from "../geometry";

function points(
  data: Float32Array,
  attribute: Float32Array,
  time: { value: number },
  vertex: string,
  fragment: string,
  extra: Record<string, { value: number }> = {},
): Points {
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(data, 3));
  geometry.setAttribute("seed", new BufferAttribute(attribute, 1));
  const material = new ShaderMaterial({
    uniforms: { time, ...extra },
    transparent: true,
    depthWrite: false,
    vertexShader: vertex,
    fragmentShader: fragment,
  });
  const mesh = new Points(geometry, material);
  mesh.frustumCulled = false;
  // Flake sizes follow the height of whatever is being drawn into, a desktop window or one eye.
  const view = new Vector4();
  material.uniforms.tall = { value: 500 };
  mesh.onBeforeRender = (renderer: WebGLRenderer) => {
    material.uniforms.tall!.value = renderer.getCurrentViewport(view).w / 2;
  };
  return mesh;
}

/** How hard it blows right now, 0 to 1: mostly still, then a gust of a few seconds. */
export function gustAt(time: number): number {
  return Math.max(0, Math.sin(time * 0.23) * Math.sin(time * 0.071 + 1.3)) ** 3;
}

/** Snow in three depths: a few large flakes by the glass, many small ones over the valley. */
export function snow(
  time: { value: number },
  drift: { value: number },
  gust: { value: number },
): Points {
  // [count, near z, far z, flake size, from x, to x, how much the wind takes it]
  const layers = [
    [90, -3.7, -4.3, 0.011, -0.8, 2.8, 1],
    [320, -4.5, -6.3, 0.012, -2, 5, 0.75],
    [480, -6.3, -8.4, 0.013, -4, 8.5, 0.55],
  ] as const;
  const random = seeded(31);
  const total = layers.reduce((sum, l) => sum + l[0], 0);
  const data = new Float32Array(total * 3);
  const size = new Float32Array(total);
  const span = new Float32Array(total * 3);
  let i = 0;
  for (const [count, near, far, flake, from, to, catches] of layers) {
    for (let k = 0; k < count; k++, i++) {
      data.set(
        [from + random() * (to - from), random() * 4.4, near + random() * (far - near)],
        i * 3,
      );
      size[i] = flake * (0.55 + random() * 0.8);
      span.set([from, to - from, catches], i * 3);
    }
  }
  const flakes = points(
    data,
    size,
    time,
    /* glsl */ `
    attribute float seed;
    attribute vec3 span;
    uniform float time, drift, gust, tall;
    varying float soft;
    void main() {
      vec3 p = position;
      float speed = 0.07 + fract(seed * 731.0) * 0.08;
      p.y = mod(p.y - time * speed, 4.4) - 0.4;
      p.x += sin(time * (0.3 + fract(seed * 173.0) * 0.4) + p.z * 9.0 + p.y * 2.1) * (0.09 + gust * 0.08);
      // The wind carries them sideways and they come round again.
      p.x = span.x + mod(p.x + drift * span.z * (0.8 + fract(seed * 311.0) * 0.4) - span.x, span.y);
      vec4 view = modelViewMatrix * vec4(p, 1.0);
      gl_Position = projectionMatrix * view;
      float px = seed * projectionMatrix[1][1] * tall / -view.z;
      gl_PointSize = max(px, 1.5);
      soft = min(1.0, px / 1.5);
    }`,
    /* glsl */ `
    varying float soft;
    void main() {
      float a = smoothstep(0.5, 0.08, length(gl_PointCoord - 0.5));
      gl_FragColor = vec4(0.78, 0.8, 0.96, a * 0.8 * soft);
      #include <colorspace_fragment>
    }`,
    { drift, gust },
  );
  flakes.geometry.setAttribute("span", new BufferAttribute(span, 3));
  return flakes;
}

/** Now and then the snow on the outer sill lets go of a clump. `edge` gives a point along the sill, 0 to 1. */
export function slide(
  edge: (k: number) => [number, number, number],
  time: { value: number },
): Points {
  const count = 46;
  const data = new Float32Array(count * 3);
  const seed = new Float32Array(count);
  const random = seeded(83);
  for (let i = 0; i < count; i++) {
    const [x, y, z] = edge(0.6 + random() * 0.14);
    data.set([x, y + random() * 0.035, z + random() * 0.03], i * 3);
    seed[i] = random();
  }
  return points(
    data,
    seed,
    time,
    /* glsl */ `
    attribute float seed;
    uniform float time, tall;
    varying float shown;
    void main() {
      // Lies still, then tips off the edge and falls, every twenty seconds or so.
      float t = max(0.0, mod(time + 12.0, 23.0) - 1.0 - seed * 0.5);
      vec3 p = position;
      p.y -= t * t * 0.55;
      p.z -= min(t, 0.2) * 0.25;
      p.x += sin(seed * 40.0 + t * 3.0) * 0.04 * t;
      vec4 view = modelViewMatrix * vec4(p, 1.0);
      gl_Position = projectionMatrix * view;
      gl_PointSize = (0.014 + seed * 0.02) * projectionMatrix[1][1] * tall / -view.z;
      shown = 1.0 - smoothstep(0.7, 1.3, t);
    }`,
    /* glsl */ `
    varying float shown;
    void main() {
      float a = smoothstep(0.5, 0.15, length(gl_PointCoord - 0.5));
      gl_FragColor = vec4(0.66, 0.7, 0.93, a * shown);
      #include <colorspace_fragment>
    }`,
  );
}
