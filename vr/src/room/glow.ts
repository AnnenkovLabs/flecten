import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  Color,
  CylinderGeometry,
  DoubleSide,
  Group,
  Mesh,
  OctahedronGeometry,
  Points,
  ShaderMaterial,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { lathe, seeded } from "./geometry";
import { FINISH } from "./glsl";
import { BULBS, CANDLES, CEILING, FIREPLACE, LAMP, onFarWall, onHearth, WINDOW } from "./layout";

/** Gives a geometry per-vertex light colour, scaled beyond one so it blooms into the tone map. */
function tinted(geometry: BufferGeometry, at: (p: Vector3, out: Color) => void): BufferGeometry {
  const position = geometry.getAttribute("position");
  const colors = new Float32Array(position.count * 3);
  const p = new Vector3();
  const c = new Color();
  for (let i = 0; i < position.count; i++) {
    at(p.fromBufferAttribute(position, i), c);
    colors.set([c.r, c.g, c.b], i * 3);
  }
  geometry.setAttribute("color", new BufferAttribute(colors, 3));
  geometry.deleteAttribute("uv");
  if (!geometry.index) geometry.setIndex([...Array(position.count).keys()]);
  return geometry;
}

/** Tags every vertex: `paper` shades towards its silhouette. */
function tagged(geometry: BufferGeometry, paper: number): BufferGeometry {
  const count = geometry.getAttribute("position").count;
  geometry.setAttribute("paper", new BufferAttribute(new Float32Array(count).fill(paper), 1));
  return geometry;
}

/** A paper lantern: warmest low in the middle, where the bulb shows through, with bamboo ribs. */
function lantern(
  profile: Array<[number, number]>,
  ribs: number,
  glowAt: number,
  spread: number,
): BufferGeometry {
  const hot = new Color(0xffdca6);
  const warm = new Color(0xffb870);
  const dim = new Color(0xd9874c);
  return tinted(
    lathe(profile, 30, (_, y) => 1 + Math.abs(Math.sin(y * ribs)) * 0.022),
    (p, c) => {
      const away = Math.abs(p.y - glowAt) / spread;
      c.copy(hot)
        .lerp(warm, Math.min(1, away * 1.4))
        .lerp(dim, Math.max(0, Math.min(1, away - 0.7)));
      const rib = Math.min(1, Math.abs(Math.sin(p.y * ribs)) * 2.4);
      c.multiplyScalar(0.78 + 0.22 * rib);
    },
  );
}

/** The lamp with its cord and the string bulbs: everything that is its own light. */
function lamps(): BufferGeometry {
  const profile: Array<[number, number]> = [];
  for (let i = 0; i <= 34; i++) {
    const a = -1.2 + (i / 34) * 2.5;
    profile.push([Math.cos(a) * LAMP.radius * 1.3, Math.sin(a) * LAMP.radius * 0.92]);
  }
  const shade = tagged(lantern(profile, 122, -0.075, 0.17), 1).translate(LAMP.x, LAMP.y, LAMP.z);
  const solid = (geometry: BufferGeometry, hex: number): BufferGeometry =>
    tagged(
      tinted(geometry, (_, c) => c.setHex(hex)),
      0,
    );
  const cord = solid(
    new CylinderGeometry(0.004, 0.004, CEILING - LAMP.y - 0.12, 6).translate(
      LAMP.x,
      (CEILING + LAMP.y + 0.12) / 2,
      LAMP.z,
    ),
    0x2f252e,
  );
  const cap = solid(
    new CylinderGeometry(0.03, 0.045, 0.035, 24).translate(
      LAMP.x,
      LAMP.y + LAMP.radius * 0.9,
      LAMP.z,
    ),
    0x6f4a35,
  );
  const bulb = new Color(0xffd9a0);
  const bulbs = BULBS.map(([u, y]) => {
    const [x, z] = onFarWall(u, 0.058);
    return tagged(
      tinted(new OctahedronGeometry(0.0125, 1), (_, c) => c.copy(bulb)),
      0,
    ).translate(x, y - 0.004, z);
  });
  return mergeGeometries([shade, cord, cap, ...bulbs])!;
}

export interface Halo {
  at: readonly [number, number, number];
  size: number;
  color: number;
  strength: number;
}

/** Soft billboards around the lights. They stand in for bloom without any post processing. */
export function halos(list: Halo[], level: { value: number }, fire: { value: number }): Mesh {
  const centre: number[] = [];
  const corner: number[] = [];
  const color: number[] = [];
  const hearth: number[] = [];
  const index: number[] = [];
  const c = new Color();
  list.forEach((halo, i) => {
    c.setHex(halo.color).multiplyScalar(halo.strength);
    for (const [x, y] of [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ] as const) {
      centre.push(...halo.at);
      corner.push((x * halo.size) / 2, (y * halo.size) / 2);
      color.push(c.r, c.g, c.b);
      hearth.push(halo.color === 0xff6a22 ? 1 : 0);
    }
    index.push(i * 4, i * 4 + 1, i * 4 + 2, i * 4, i * 4 + 2, i * 4 + 3);
  });
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(centre), 3));
  geometry.setAttribute("corner", new BufferAttribute(new Float32Array(corner), 2));
  geometry.setAttribute("tint", new BufferAttribute(new Float32Array(color), 3));
  geometry.setAttribute("hearth", new BufferAttribute(new Float32Array(hearth), 1));
  geometry.setIndex(index);
  const material = new ShaderMaterial({
    uniforms: { level, fire },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec2 corner;
      attribute vec3 tint;
      attribute float hearth;
      uniform float level, fire;
      varying vec2 at;
      varying vec3 glow;
      void main() {
        vec4 view = modelViewMatrix * vec4(position, 1.0);
        // Pulled towards the eye so it does not cut into the wall behind its lamp.
        float near = 1.0 - min(0.3, length(corner) * 0.5 / length(view.xyz));
        view.xyz *= near;
        view.xy += corner * near;
        at = sign(corner);
        glow = tint * mix(level, fire, hearth);
        gl_Position = projectionMatrix * view;
      }`,
    fragmentShader: /* glsl */ `
      varying vec2 at;
      varying vec3 glow;
      void main() {
        float r = max(0.0, 1.0 - length(at));
        gl_FragColor = vec4(glow * r * r * r, 1.0);
        ${FINISH}
      }`,
  });
  const mesh = new Mesh(geometry, material);
  mesh.frustumCulled = false;
  mesh.renderOrder = 3;
  return mesh;
}

/** Dust turning slowly in the lamp's cone. */
function dust(time: { value: number }): Points {
  const count = 110;
  const random = seeded(5);
  const seeds = new Float32Array(count * 3);
  for (let i = 0; i < count; i++) seeds.set([random(), random(), random()], i * 3);
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(seeds, 3));
  const material = new ShaderMaterial({
    uniforms: { time, top: { value: new Vector3(LAMP.x, LAMP.y - 0.14, LAMP.z) } },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      uniform float time;
      uniform vec3 top;
      varying float shine;
      void main() {
        float depth = fract(position.y - time * (0.004 + position.x * 0.006));
        float a = position.x * 40.0 + time * (position.z - 0.5) * 0.12;
        float r = sqrt(position.z) * (0.12 + depth * 0.5);
        vec3 p = top + vec3(cos(a) * r + sin(time * 0.21 + position.z * 30.0) * 0.03, -depth * 0.95, sin(a) * r);
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        gl_PointSize = clamp((0.0022 + position.x * 0.002) * projectionMatrix[1][1] * 500.0 / -view.z, 1.0, 5.0);
        shine = (1.0 - depth) * smoothstep(0.0, 0.1, depth) * (0.5 + 0.5 * sin(time * (0.4 + position.x) + position.z * 60.0));
      }`,
    fragmentShader: /* glsl */ `
      varying float shine;
      void main() {
        float a = smoothstep(0.5, 0.1, length(gl_PointCoord - 0.5));
        gl_FragColor = vec4(vec3(1.0, 0.72, 0.42) * a * shine * 0.3, 1.0);
        #include <colorspace_fragment>
      }`,
  });
  const points = new Points(geometry, material);
  points.frustumCulled = false;
  return points;
}

export function createGlow(time: { value: number }): {
  group: Group;
  set(lamp: number, fire: number): void;
} {
  const group = new Group();
  const lampLevel = { value: 1 };
  const fireLevel = { value: 1 };
  // No tone mapping: these are the light itself, and it would wash warm paper out to lime.
  // Both sides: the open bottom shows the glowing inside of the shade.
  const material = new ShaderMaterial({
    side: DoubleSide,
    uniforms: { level: lampLevel },
    vertexShader: /* glsl */ `
      attribute vec3 color;
      attribute float paper;
      uniform float level;
      varying vec3 glow, facing, toEye;
      varying float soft;
      void main() {
        vec4 view = modelViewMatrix * vec4(position, 1.0);
        glow = color * min(level, 1.04);
        soft = paper;
        facing = normalMatrix * normal;
        toEye = -view.xyz;
        gl_Position = projectionMatrix * view;
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 glow, facing, toEye;
      varying float soft;
      void main() {
        // Paper seen at a slant passes less light, which rounds the globe.
        float slant = abs(dot(normalize(facing), normalize(toEye)));
        gl_FragColor = vec4(glow * mix(1.0, 0.55 + 0.45 * pow(slant, 0.7), soft), 1.0);
        #include <colorspace_fragment>
        gl_FragColor.rgb += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
      }`,
  });
  const list: Halo[] = [
    {
      at: [LAMP.x, LAMP.y - 0.04, LAMP.z],
      size: 1.05,
      color: 0xff8a3a,
      strength: 0.085,
    },
  ];
  BULBS.forEach(([u, y], i) => {
    const [x, z] = onFarWall(u, 0.075);
    if (i % 2 === 0) list.push({ at: [x, y, z], size: 0.17, color: 0xffa24e, strength: 0.36 });
  });
  const [wx, wz] = onFarWall((WINDOW.u0 + WINDOW.u1) / 2, 0.03);
  list.push({
    at: [wx, (WINDOW.y0 + WINDOW.y1) / 2 + 0.15, wz],
    size: 2.7,
    color: 0x4a5cc4,
    strength: 0.06,
  });
  for (const [i, [dx, tip]] of CANDLES.entries()) {
    list.push({
      at: onHearth(dx, tip + 0.035, FIREPLACE.depth + 0.12 + i * 0.045),
      size: 0.24,
      color: 0xff9a40,
      strength: 0.2,
    });
  }
  list.push({
    at: onHearth(0, 0.34, FIREPLACE.depth + 0.04),
    size: 1.25,
    color: 0xff6a22,
    strength: 0.12,
  });
  group.add(new Mesh(lamps(), material), halos(list, lampLevel, fireLevel), dust(time));
  return {
    group,
    set(lamp, fire) {
      lampLevel.value = lamp;
      fireLevel.value = fire;
    },
  };
}
