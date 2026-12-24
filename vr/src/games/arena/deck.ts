// The round deck of old planks under the person's feet, dusted with snow, dark but for what the lamps throw.
import {
  CanvasTexture,
  CircleGeometry,
  CylinderGeometry,
  Group,
  Mesh,
  RingGeometry,
  ShaderMaterial,
  SRGBColorSpace,
} from "three";
import { seeded } from "../../room/geometry";
import { FINISH } from "../../room/glsl";
import { DECK_GLSL, GLOW_GLSL, GLSL, type Shared } from "./shared";

export const DECK = 1.3;
const SIZE = 1024;
const PLANKS = 15;

function planks(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIZE;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  const random = seeded(12);
  const high = SIZE / PLANKS;
  for (let row = 0; row < PLANKS; row++) {
    const y = row * high;
    let x = -random() * 500;
    while (x < SIZE) {
      const long = 320 + random() * 520;
      const tone = 0.82 + random() * 0.34;
      g.fillStyle = `rgb(${(96 * tone) | 0},${(80 * tone) | 0},${(70 * tone) | 0})`;
      g.fillRect(x, y, long, high);
      for (let i = 0; i < 22; i++) {
        g.strokeStyle = i % 3 ? "rgba(20,10,8,0.3)" : "rgba(210,180,150,0.16)";
        g.lineWidth = 0.7 + random() * 2.4;
        const at = y + random() * high;
        g.beginPath();
        g.moveTo(x, at);
        g.bezierCurveTo(
          x + long * 0.3,
          at + random() * 9 - 4,
          x + long * 0.7,
          at + random() * 9 - 4,
          x + long,
          at,
        );
        g.stroke();
      }
      // The gap to the next plank and the two nails at its end.
      g.fillStyle = "rgba(8,4,6,0.85)";
      g.fillRect(x, y, 4, high);
      for (const dy of [0.28, 0.72]) {
        g.beginPath();
        g.arc(x + 17, y + high * dy, 4, 0, Math.PI * 2);
        g.fill();
      }
      x += long;
    }
    g.fillStyle = "rgba(8,4,6,0.8)";
    g.fillRect(0, y, SIZE, 4.5);
    // Snow lying in the joints.
    g.fillStyle = "rgba(200,214,244,0.5)";
    for (let i = 0; i < 60; i++)
      g.fillRect(random() * SIZE, y + 4 + random() * 3, 4 + random() * 26, 1.5 + random() * 2);
  }
  // A dusting that thickens towards the edge, where nobody treads.
  for (let i = 0; i < 16000; i++) {
    const a = random() * Math.PI * 2;
    const r = (0.25 + 0.75 * random() ** 0.35) * (SIZE / 2);
    const edge = r / (SIZE / 2);
    g.fillStyle = `rgba(214,226,252,${0.03 + 0.12 * edge ** 4})`;
    g.beginPath();
    g.arc(
      SIZE / 2 + Math.cos(a) * r,
      SIZE / 2 + Math.sin(a) * r,
      0.8 + random() * 3.5 * edge ** 3,
      0,
      Math.PI * 2,
    );
    g.fill();
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

export function createDeck(shared: Shared): Group {
  const material = (map: CanvasTexture | null, snow: boolean): ShaderMaterial =>
    new ShaderMaterial({
      uniforms: { ...shared, map: { value: map } },
      defines: snow ? { SNOW: "" } : {},
      vertexShader: /* glsl */ `
        varying vec3 vWorld;
        varying vec2 vUv;
        varying float vOut;
        void main() {
          vUv = uv;
          vOut = length(position.xz) / ${DECK.toFixed(2)};
          vec4 world = modelMatrix * vec4(position, 1.0);
          vWorld = world.xyz;
          gl_Position = projectionMatrix * viewMatrix * world;
        }`,
      fragmentShader: /* glsl */ `
        uniform sampler2D map;
        uniform float light;
        uniform vec3 wash[2];
        varying vec3 vWorld;
        varying vec2 vUv;
        varying float vOut;
        ${GLSL}
        ${DECK_GLSL}
        ${GLOW_GLSL}
        void main() {
          #ifdef SNOW
            vec3 base = vec3(0.1, 0.14, 0.26);
          #else
            vec3 base = texture2D(map, vUv).rgb;
          #endif
          // Faint sky from above, the small bulbs from the rim, and what the lamps throw from each side.
          float rim = smoothstep(0.6, 1.02, vOut);
          vec3 lit = vec3(0.035, 0.05, 0.1) + vec3(0.16, 0.08, 0.03) * rim * rim;
          lit += wash[vWorld.x > 0.0 ? 1 : 0] * (0.5 + rim);
          vec3 c = base * lit + struck(vWorld.xz);
          c += lanes(vWorld.xz) * smoothstep(0.25, 0.9, -vWorld.z) * 0.7;
          gl_FragColor = vec4(c * light, 1.0);
          ${FINISH}
        }`,
    });
  const map = planks();
  const top = new Mesh(new CircleGeometry(DECK, 64).rotateX(-Math.PI / 2), material(map, false));
  const lip = new Mesh(
    new RingGeometry(DECK - 0.012, DECK + 0.05, 72).rotateX(-Math.PI / 2).translate(0, 0.006, 0),
    material(null, true),
  );
  const skirt = new Mesh(
    new CylinderGeometry(DECK + 0.05, DECK - 0.04, 0.16, 72, 1, true).translate(0, -0.074, 0),
    material(map, false),
  );
  const object = new Group();
  object.add(top, lip, skirt);
  return object;
}
