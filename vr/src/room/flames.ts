/**
 * The living flames: a few cards at different depths whose tongues are warped and eaten
 * by scrolling noise, a white-hot root, sooty tips; and the two candles on the mantel.
 */
import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial } from "three";
import { FINISH } from "./glsl";
import { CANDLES, FIREPLACE, onHearth } from "./layout";
import { noiseTexture } from "./noise";

/** [across, out from the wall, base height, width, height, strength] */
const CARDS = [
  [0, 0.11, 0.15, 0.66, 0.56, 0.8],
  [-0.13, 0.17, 0.15, 0.34, 0.46, 0.75],
  [0.14, 0.19, 0.14, 0.32, 0.4, 0.75],
  [0.01, 0.245, 0.12, 0.46, 0.25, 0.8],
] as const;

export function createFlames(time: { value: number }, strength: { value: number }): Mesh {
  const position: number[] = [];
  const uv: number[] = [];
  const card: number[] = [];
  const index: number[] = [];
  const quad = (
    at: (u: number, v: number) => [number, number, number],
    seed: number,
    power: number,
    candle: number,
  ): void => {
    const start = position.length / 3;
    for (const [u, v] of [
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 1],
    ] as const) {
      position.push(...at(u, v));
      uv.push(u, v);
      card.push(seed, power, candle);
    }
    index.push(start, start + 1, start + 2, start, start + 2, start + 3);
  };
  CARDS.forEach(([x, out, base, w, h, power], i) => {
    quad((u, v) => onHearth(x + (u - 0.5) * w, base + v * h, out), i * 0.273, power, 0);
  });
  CANDLES.forEach(([dx, tip], i) => {
    quad(
      (u, v) =>
        onHearth(
          dx + (u - 0.5) * 0.04,
          tip + 0.004 + v * 0.072,
          FIREPLACE.depth + 0.102 + i * 0.045,
        ),
      0.37 + i * 0.41,
      1,
      1,
    );
  });
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("uv", new BufferAttribute(new Float32Array(uv), 2));
  geometry.setAttribute("card", new BufferAttribute(new Float32Array(card), 3));
  geometry.setIndex(index);
  const material = new ShaderMaterial({
    uniforms: { time, strength, noise: { value: noiseTexture() } },
    transparent: true,
    depthWrite: false,
    premultipliedAlpha: true,
    vertexShader: /* glsl */ `
      attribute vec3 card;
      uniform float strength;
      varying vec2 at;
      varying vec3 kind;
      void main() {
        at = uv;
        kind = card;
        vec3 p = position;
        p.y += (1.0 - card.z) * (strength - 1.0) * 0.16 * uv.y;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform float time, strength;
      uniform sampler2D noise;
      varying vec2 at;
      varying vec3 kind;
      void main() {
        float t = time + kind.x * 17.0;
        float heat, soot, height;
        vec3 c;
        if (kind.z > 0.5) {
          // A candle: one quiet tear that leans and stretches.
          float sway = (texture2D(noise, vec2(kind.x, t * 0.21)).r - 0.5) * 0.7;
          float tall = 0.82 + 0.36 * texture2D(noise, vec2(t * 0.33, kind.x)).g;
          vec2 q = vec2((at.x - 0.5) * 2.0 - sway * at.y * at.y, at.y / tall);
          float body = 1.0 - length(vec2(q.x / max(0.12, 1.0 - q.y * q.y) * 1.9, (q.y - 0.34) * 1.75));
          float a = smoothstep(-0.05, 0.45, body);
          c = mix(vec3(1.4, 0.45, 0.05), vec3(2.4, 1.8, 0.8), smoothstep(0.25, 0.75, body));
          c = mix(vec3(0.15, 0.25, 0.9), c, smoothstep(0.04, 0.24, q.y));
          gl_FragColor = vec4(c, 1.0);
          ${FINISH}
          gl_FragColor = vec4(gl_FragColor.rgb * a, a * 0.55);
          return;
        }
        vec2 slow = texture2D(noise, vec2(at.x * 0.8 + kind.x, at.y * 0.42 - t * 0.3)).rg - 0.5;
        vec2 fast = texture2D(noise, vec2(at.x * 1.7 - kind.x, at.y * 0.8 - t * 0.66)).gr - 0.5;
        float x = (at.x - 0.5) * 2.0 + (slow.x * 1.5 + fast.x * 0.8) * (at.y + 0.18);
        height = at.y + (slow.y * 0.55 + fast.y * 0.35) * at.y;
        // Separate tongues: the reach of the fire differs from place to place and keeps changing.
        float reach = texture2D(noise, vec2(x * 0.42 + kind.x * 3.0, t * 0.19)).r;
        float top = max(0.0, 1.0 - x * x) * (0.2 + 1.25 * smoothstep(0.25, 0.75, reach));
        float eaten = texture2D(noise, vec2(at.x * 2.6 + kind.x + slow.x * 0.6, at.y * 0.85 - t * 0.92)).r - 0.5;
        heat = (top - height) / max(top, 0.05) - eaten * (0.45 + height * 1.5);
        float frame = smoothstep(0.0, 0.1, at.x) * smoothstep(0.0, 0.1, 1.0 - at.x) * smoothstep(0.0, 0.1, at.y) * smoothstep(0.0, 0.06, 1.0 - at.y);
        float a = smoothstep(0.0, 0.32, heat) * frame;
        c = mix(vec3(0.42, 0.016, 0.0), vec3(1.2, 0.2, 0.004), smoothstep(0.06, 0.42, heat));
        c = mix(c, vec3(2.0, 0.72, 0.04), smoothstep(0.42, 0.8, heat) * (1.0 - smoothstep(0.35, 0.8, height)));
        c = mix(c, vec3(2.6, 1.7, 0.55), smoothstep(0.72, 1.05, heat) * (1.0 - smoothstep(0.08, 0.36, height)));
        // Tips darken into soot where the flame gives up.
        c *= 1.0 - 0.55 * smoothstep(0.45, 0.95, height);
        soot = smoothstep(-0.3, 0.02, heat) * (1.0 - a) * smoothstep(0.3, 0.75, height) * frame * 0.34;
        gl_FragColor = vec4(c, 1.0);
        ${FINISH}
        float glow = a * kind.y * min(1.25, strength);
        gl_FragColor = vec4(gl_FragColor.rgb * glow, a * kind.y * 0.5 + soot);
      }`,
  });
  const mesh = new Mesh(geometry, material);
  mesh.renderOrder = 2;
  return mesh;
}
