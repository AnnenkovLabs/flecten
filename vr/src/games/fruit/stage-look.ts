// How the veranda looks: the plank picture, the lit wood and snow, and the two paper lanterns with their halos.
import {
  AdditiveBlending,
  BufferAttribute,
  type BufferGeometry,
  CanvasTexture,
  CylinderGeometry,
  DoubleSide,
  Mesh,
  PlaneGeometry,
  RepeatWrapping,
  ShaderMaterial,
  SphereGeometry,
  SRGBColorSpace,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { FINISH } from "../../room/glsl";
import { seeded } from "../random";
import { START } from "./field";
import { LIGHT, LIGHT_GLSL } from "./light";
import { noiseTexture } from "./noise";

export const WALL = 3.25;
export const TOP = 3.4;
/** Metres of wall one width of the plank picture covers. */
export const PLANKS = 3.9;
export const LAMPS = [-40, 40].map((degrees) => {
  const a = (degrees * Math.PI) / 180;
  return new Vector3(Math.sin(a) * (WALL - 0.3), 2.32, -Math.cos(a) * (WALL - 0.3));
});

function planks(): CanvasTexture {
  const size = 1024;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  const random = seeded(31);
  const widths: number[] = [];
  for (let x = 0; x < size; ) {
    const wide = Math.min(size - x, 44 + random() * 26);
    widths.push(size - x - wide < 30 ? size - x : wide);
    x += widths.at(-1)!;
  }
  let x = 0;
  for (const wide of widths) {
    const tone = 0.82 + random() * 0.34;
    const red = random() * 10;
    g.fillStyle = `rgb(${(132 + red) * tone},${80 * tone},${42 * tone})`;
    g.fillRect(x, 0, wide, size);
    // Grain running up the plank, bending round a knot or two.
    const knot = [x + wide * (0.3 + random() * 0.4), random() * size] as const;
    for (let i = 0; i < 26; i++) {
      const at = x + 3 + random() * (wide - 6);
      const bend = Math.abs(at - knot[0]) < 16 ? Math.sign(at - knot[0]) * 10 : 0;
      g.strokeStyle = i % 3 ? `rgba(60,28,10,${0.12 + random() * 0.3})` : "rgba(255,200,130,0.12)";
      g.lineWidth = 0.6 + random() * 2.2;
      g.beginPath();
      g.moveTo(at, 0);
      g.bezierCurveTo(
        at + random() * 8 - 4,
        knot[1] - 180,
        at + bend * 2,
        knot[1],
        at,
        knot[1] + 180,
      );
      g.lineTo(at + random() * 6 - 3, size);
      g.stroke();
    }
    if (random() < 0.6) {
      for (let ring = 4; ring > 0; ring--) {
        g.fillStyle = ring % 2 ? "rgba(52,24,8,0.75)" : "rgba(120,70,34,0.7)";
        g.beginPath();
        g.ellipse(knot[0], knot[1], ring * 2.2, ring * 4, 0, 0, Math.PI * 2);
        g.fill();
      }
    }
    // The joint: a dark gap, a lit bevel beside it.
    g.fillStyle = "rgba(20,8,2,0.85)";
    g.fillRect(x, 0, 3, size);
    g.fillStyle = "rgba(255,206,140,0.22)";
    g.fillRect(x + 3, 0, 2, size);
    g.fillStyle = "rgba(30,14,6,0.8)";
    for (const y of [70, 560]) {
      g.beginPath();
      g.arc(x + wide / 2, y + random() * 12, 3, 0, Math.PI * 2);
      g.fill();
    }
    x += wide;
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.wrapS = map.wrapT = RepeatWrapping;
  map.anisotropy = 4;
  return map;
}

const SURFACE = new ShaderMaterial({
  uniforms: { ...LIGHT, map: { value: null }, noise: { value: null } },
  side: DoubleSide,
  vertexShader: /* glsl */ `
    attribute float surface;
    varying vec3 vWorld, vNormal, vLocal;
    varying vec2 vUv;
    varying float vSurface;
    void main() {
      vUv = uv;
      vSurface = surface;
      vLocal = position;
      vNormal = normal;
      vec4 world = modelMatrix * vec4(position, 1.0);
      vWorld = world.xyz;
      gl_Position = projectionMatrix * viewMatrix * world;
    }`,
  fragmentShader: /* glsl */ `
    uniform sampler2D map, noise;
    varying vec3 vWorld, vNormal, vLocal;
    varying vec2 vUv;
    varying float vSurface;
    ${LIGHT_GLSL}
    // Snow is never one flat tone: soft hollows and crumbs, the same on the bank and on the boards.
    float mottle(vec2 p) {
      return 0.78 + 0.3 * texture2D(noise, p * 1.7).g + 0.14 * texture2D(noise, p * 7.0).r;
    }
    void main() {
      vec3 n = normalize(vNormal);
      vec3 view = normalize(cameraPosition - vWorld);
      if (dot(n, view) < 0.0) n = -n;
      vec3 warm = lanterns(vWorld, n);
      vec3 col;
      float high = vLocal.y;
      float side = abs(atan(vLocal.x, -vLocal.z));
      if (vSurface > 1.5) {
        // The bank is as white at its foot as the drift on the boards, and lighter along its crest.
        float crest = high < 0.5 ? max(high, 0.0) * 1.1 : 0.08 * n.y - 0.07;
        col = linear(206.0, 220.0, 252.0) * (0.5 + crest) * mottle(vLocal.xz) + linear(255.0, 190.0, 120.0) * warm * 0.16;
      } else {
        vec3 wood = texture2D(map, vUv).rgb;
        col = mix(vec3(dot(wood, vec3(0.333))), wood, 0.86) * (vec3(0.14, 0.14, 0.22) + warm * 0.36);
        // Where the planks meet the floor and at the far ends it gets dim.
        float shade = vSurface > 0.5 ? 0.75 - 0.3 * smoothstep(2.6, 3.25, length(vLocal.xz)) : 0.45 + 0.55 * smoothstep(0.0, 0.55, high);
        float out_ = length(vLocal.xz);
        col *= shade * (1.0 - 0.55 * smoothstep(1.0, 1.32, side) * smoothstep(1.4, 2.2, out_));
        if (vSurface > 0.5) {
          // Snow blown in over the front ledge, in ragged drifts with a few patches further in.
          vec4 drift = texture2D(noise, vLocal.xz * 0.9 + 0.21);
          float near_ = abs(out_ - ${(START - 0.04).toFixed(2)}) - 0.16 - (drift.g - 0.5) * 0.7;
          float snow = smoothstep(0.16, -0.04, near_) * (1.0 - smoothstep(1.05, 1.33, side));
          vec3 white = linear(206.0, 220.0, 252.0) * 0.5 * mottle(vLocal.xz) + linear(255.0, 190.0, 120.0) * warm * 0.16;
          col = mix(col, white, snow * (0.85 + 0.15 * drift.r));
        }
      }
      // Frost creeps in from the edges while time is frozen.
      if (frost > 0.001 && vSurface < 0.5) {
        // Ferns of crystals: two stretched noises laid across each other.
        float reach = texture2D(noise, vUv * 1.4 + 0.4).g;
        vec2 bent = vUv + texture2D(noise, vUv * 2.7).g * 0.22;
        float fern = texture2D(noise, vec2(bent.x * 2.6 + bent.y * 1.9, (bent.y - bent.x * 0.8) * 0.6)).r;
        float other = texture2D(noise, vec2(bent.x * 1.7 - bent.y * 2.4, (bent.y * 0.7 + bent.x) * 0.6) + 0.37).r;
        float edge = max(max((high - 2.55) / 0.85, (side - 0.85) / 0.45), (0.42 - high) * 2.2);
        float ice = clamp(edge + (reach - 0.5) * 1.3 - (1.0 - frost) * 1.3, 0.0, 1.0);
        float spikes = smoothstep(0.55, 0.85, max(fern, other));
        col = mix(col, linear(196.0, 228.0, 255.0) * 0.8, min(1.0, ice * (0.35 + 1.5 * spikes)));
        col = mix(col, col * vec3(0.66, 0.9, 1.45), frost * 0.55);
      }
      gl_FragColor = vec4(col, 1.0);
      ${FINISH}
    }`,
});

/** Both paper lanterns with their caps and cords. */
export function lanterns(): Mesh {
  const parts: BufferGeometry[] = [];
  for (const at of LAMPS) {
    const add = (geometry: BufferGeometry, paper: number): void => {
      geometry.translate(at.x, at.y, at.z);
      const count = geometry.getAttribute("position").count;
      geometry.setAttribute("paper", new BufferAttribute(new Float32Array(count).fill(paper), 1));
      parts.push(geometry);
    };
    add(new SphereGeometry(1, 24, 16).scale(0.17, 0.215, 0.17), 1);
    for (const side of [-1, 1])
      add(new CylinderGeometry(0.075, 0.075, 0.04, 16).translate(0, side * 0.215, 0), 0);
    add(
      new CylinderGeometry(0.006, 0.006, TOP - at.y - 0.23, 6).translate(
        0,
        (TOP - at.y + 0.23) / 2,
        0,
      ),
      0,
    );
  }
  return new Mesh(
    mergeGeometries(parts)!,
    new ShaderMaterial({
      uniforms: { ...LIGHT },
      vertexShader: /* glsl */ `
        attribute float paper;
        varying float vPaper, vRound, vRib;
        void main() {
          vPaper = paper;
          vec4 world = modelMatrix * vec4(position, 1.0);
          vRound = abs(dot(normalize(mat3(modelMatrix) * normal), normalize(cameraPosition - world.xyz)));
          vRib = position.y;
          gl_Position = projectionMatrix * viewMatrix * world;
        }`,
      fragmentShader: /* glsl */ `
        varying float vPaper, vRound, vRib;
        ${LIGHT_GLSL}
        void main() {
          vec3 col = linear(40.0, 22.0, 14.0);
          if (vPaper > 0.5) {
            float rib = 0.86 + 0.14 * smoothstep(0.2, 0.55, abs(fract(vRib * 24.0) - 0.5));
            col = mix(linear(214.0, 96.0, 36.0), linear(255.0, 226.0, 160.0), vRound * vRound) * rib * lamp * vec3(1.0, 1.45, 2.3);
          }
          gl_FragColor = vec4(col, 1.0);
          ${FINISH}
        }`,
    }),
  );
}

export function halos(): Mesh {
  const parts = LAMPS.map((at) =>
    new PlaneGeometry(0.95, 0.95)
      .rotateY(Math.atan2(-at.x, -at.z))
      .translate(at.x * 0.985, at.y, at.z * 0.985),
  );
  const mesh = new Mesh(
    mergeGeometries(parts)!,
    new ShaderMaterial({
      uniforms: { ...LIGHT },
      transparent: true,
      depthWrite: false,
      blending: AdditiveBlending,
      vertexShader:
        "varying vec2 v; void main() { v = uv * 2.0 - 1.0; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }",
      fragmentShader: /* glsl */ `
        varying vec2 v;
        ${LIGHT_GLSL}
        void main() {
          float d = max(0.0, 1.0 - dot(v, v));
          gl_FragColor = vec4(lamp * d * d * d * 0.16, 1.0);
          ${FINISH}
        }`,
    }),
  );
  mesh.renderOrder = 3;
  return mesh;
}

export function surface(): ShaderMaterial {
  SURFACE.uniforms.map = { value: planks() };
  SURFACE.uniforms.noise = { value: noiseTexture() };
  return SURFACE;
}
