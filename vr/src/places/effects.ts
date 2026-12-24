/** What glows or moves in the hall and the library: the snow window, lamp glass, the light in a door's gap. */
import {
  BufferAttribute,
  BufferGeometry,
  CircleGeometry,
  Color,
  CylinderGeometry,
  Mesh,
  MeshBasicMaterial,
  PlaneGeometry,
  Points,
  ShaderMaterial,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { lathe, seeded } from "../room/geometry";
import { FINISH } from "../room/glsl";

const UV_VERTEX = /* glsl */ `
  varying vec2 at;
  void main() {
    at = uv * 2.0 - 1.0;
    gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  }`;

/** A round window on the winter evening: dusk, a few lit windows low down, and falling snow. */
export function snowWindow(radius: number, time: { value: number }): Mesh {
  return new Mesh(
    new CircleGeometry(radius, 40),
    new ShaderMaterial({
      uniforms: { time },
      vertexShader: UV_VERTEX,
      fragmentShader: /* glsl */ `
        uniform float time;
        varying vec2 at;
        float chance(vec2 cell) { return fract(sin(dot(cell, vec2(41.3, 289.1))) * 43758.5453); }
        void main() {
          vec3 col = mix(vec3(0.085, 0.11, 0.24), vec3(0.015, 0.025, 0.085), smoothstep(-0.6, 0.9, at.y));
          // The dark roofs of the village, with a window here and there.
          float roof = -0.45 + 0.16 * abs(fract(at.x * 1.7 + 0.2) - 0.5) + 0.06 * sin(at.x * 9.0);
          if (at.y < roof) {
            col = vec3(0.012, 0.012, 0.03);
            vec2 cell = floor(at * vec2(13.0, 11.0));
            vec2 f = abs(fract(at * vec2(13.0, 11.0)) - 0.5);
            if (chance(cell) > 0.86 && max(f.x, f.y) < 0.26) col = vec3(0.9, 0.48, 0.14);
          }
          for (int i = 0; i < 3; i++) {
            float scale = 5.0 + float(i) * 4.0;
            vec2 p = at * scale;
            p.y += time * (0.55 + 0.2 * float(i));
            p.x += sin(time * 0.4 + float(i) * 2.0 + p.y * 0.7) * 0.25;
            vec2 cell = floor(p);
            vec2 flake = vec2(chance(cell + 1.7), chance(cell + 9.2)) * 0.6 + 0.2;
            float d = length(fract(p) - flake);
            float shown = step(0.45, chance(cell + float(i) * 13.0));
            col += vec3(0.62, 0.7, 0.9) * shown * smoothstep(0.14 - float(i) * 0.025, 0.02, d) * (0.75 - float(i) * 0.18);
          }
          // Frost at the rim.
          col += vec3(0.2, 0.25, 0.4) * smoothstep(0.72, 1.0, length(at)) * 0.55;
          gl_FragColor = vec4(col, 1.0);
          ${FINISH}
        }`,
    }),
  );
}

/** Warm light seen past a door that is swinging open. */
export function warmGap(width: number, height: number): Mesh {
  return new Mesh(
    new PlaneGeometry(width, height),
    new ShaderMaterial({
      vertexShader: UV_VERTEX,
      fragmentShader: /* glsl */ `
        varying vec2 at;
        void main() {
          float middle = 1.0 - smoothstep(0.1, 1.25, length(at * vec2(1.0, 0.8) - vec2(0.0, -0.1)));
          gl_FragColor = vec4(mix(vec3(0.3, 0.09, 0.02), vec3(1.0, 0.68, 0.34), middle), 1.0);
          #include <colorspace_fragment>
        }`,
    }),
  );
}

export interface Glass {
  at: readonly [number, number, number];
  /** A lantern is eight flat panes; a shade is a paper bell. */
  kind: "lantern" | "shade";
  level: number;
}

/** All the lamp glass of a place as one mesh that gives its own light. */
export function lampGlass(list: readonly Glass[]): Mesh {
  const parts = list.map(({ at, kind, level }) => {
    const shape =
      kind === "lantern"
        ? new CylinderGeometry(0.032, 0.026, 0.11, 8, 2, true).toNonIndexed()
        : lathe(
            [
              [0.17, -0.11],
              [0.158, -0.02],
              [0.115, 0.08],
              [0.055, 0.12],
              [0, 0.128],
            ],
            32,
          ).toNonIndexed();
    shape.translate(...at);
    const position = shape.getAttribute("position");
    const colors = new Float32Array(position.count * 3);
    const hot = new Color(0xffd9a0).multiplyScalar(level);
    const dim = new Color(kind === "lantern" ? 0xd98a42 : 0xc9733e).multiplyScalar(level);
    const c = new Color();
    for (let i = 0; i < position.count; i++) {
      const away = Math.abs(position.getY(i) - at[1] + (kind === "shade" ? 0.05 : 0)) / 0.12;
      c.copy(hot).lerp(dim, Math.min(1, away));
      // Alternate panes catch the light differently.
      if (kind === "lantern" && Math.floor(i / 6) % 2) c.multiplyScalar(0.82);
      colors.set([c.r, c.g, c.b], i * 3);
    }
    shape.setAttribute("color", new BufferAttribute(colors, 3));
    shape.deleteAttribute("uv");
    shape.deleteAttribute("normal");
    return shape;
  });
  const material = new MeshBasicMaterial({ vertexColors: true, toneMapped: false, side: 2 });
  return new Mesh(mergeGeometries(parts)!, material);
}

/** Little bulbs on a string, as one mesh. */
export function bulbs(list: ReadonlyArray<readonly [number, number, number]>): Mesh {
  const one = new CylinderGeometry(0.009, 0.006, 0.02, 6);
  const parts = list.map(([x, y, z]) => one.clone().translate(x, y - 0.006, z));
  return new Mesh(
    mergeGeometries(parts)!,
    new MeshBasicMaterial({ color: 0xffd9a0, toneMapped: false }),
  );
}

const PUFF = 0.7;

/** A little cloud of dust where a book lands. */
export function dustPuff() {
  const count = 36;
  const random = seeded(19);
  const seeds = new Float32Array(count * 3);
  for (let i = 0; i < seeds.length; i++) seeds[i] = random() * 2 - 1;
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(seeds, 3));
  const age = { value: 0 };
  const points = new Points(
    geometry,
    new ShaderMaterial({
      uniforms: { age },
      transparent: true,
      depthWrite: false,
      vertexShader: /* glsl */ `
        uniform float age;
        varying float fade;
        void main() {
          float spread = 1.0 - (1.0 - age) * (1.0 - age);
          vec3 p = vec3(position.x * 0.15, -0.11 + abs(position.y) * 0.05, 0.02 + position.z * 0.07) * (0.6 + spread * 0.7);
          p.y -= age * age * 0.05;
          vec4 view = modelViewMatrix * vec4(p, 1.0);
          gl_Position = projectionMatrix * view;
          gl_PointSize = (0.012 + abs(position.z) * 0.02) * (0.5 + spread) * projectionMatrix[1][1] * 500.0 / -view.z;
          fade = 1.0 - age;
        }`,
      fragmentShader: /* glsl */ `
        varying float fade;
        void main() {
          float a = smoothstep(0.5, 0.0, length(gl_PointCoord - 0.5));
          gl_FragColor = vec4(0.95, 0.82, 0.66, a * fade * 0.45);
          #include <colorspace_fragment>
        }`,
    }),
  );
  points.frustumCulled = false;
  points.visible = false;
  return {
    object: points,
    burst(x: number, y: number, z: number): void {
      points.position.set(x, y, z);
      age.value = 0;
      points.visible = true;
    },
    update(dt: number): void {
      if (!points.visible) return;
      age.value = Math.min(1, age.value + dt / PUFF);
      points.visible = age.value < 1;
    },
  };
}
