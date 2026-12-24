// What a hit brought: its number flies away down the track, small and quickly gone. All in one draw.
import {
  AdditiveBlending,
  CanvasTexture,
  DynamicDrawUsage,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  PlaneGeometry,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";

const NUMBERS = 8;
const DIGITS = 4;
const SECONDS = 0.7;
/** How far ahead a number has flown when it is gone, and the size of a digit. */
const FAR = -7;
const WIDE = 0.11;
const HIGH = 0.18;

export interface Numbers {
  object: InstancedMesh;
  /** `from` is in the object's own space. */
  add(value: number, from: Vector3): void;
  update(dt: number): void;
  clear(): void;
}

function atlas(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = 640;
  canvas.height = 96;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.font = "800 84px Nunito, system-ui, sans-serif";
  g.fillStyle = "#fff";
  for (let i = 0; i < 10; i++) g.fillText(String(i), i * 64 + 32, 52);
  return new CanvasTexture(canvas);
}

export function createNumbers(): Numbers {
  const geometry = new PlaneGeometry(WIDE, HIGH);
  /** The digit and how strongly it shows. */
  const glyph = new InstancedBufferAttribute(new Float32Array(NUMBERS * DIGITS * 2), 2).setUsage(
    DynamicDrawUsage,
  );
  geometry.setAttribute("glyph", glyph);
  const material = new ShaderMaterial({
    uniforms: { map: { value: null as CanvasTexture | null } },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec2 glyph;
      varying vec2 vUv;
      varying float vShow;
      void main() {
        vUv = vec2((uv.x + glyph.x) * 0.1, uv.y);
        vShow = glyph.y;
        gl_Position = projectionMatrix * modelViewMatrix * instanceMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D map;
      varying vec2 vUv;
      varying float vShow;
      void main() {
        gl_FragColor = vec4(vec3(0.85, 0.88, 1.0), texture2D(map, vUv).a * vShow);
        ${FINISH}
      }`,
  });
  const object = new InstancedMesh(geometry, material, NUMBERS * DIGITS);
  object.frustumCulled = false;
  object.instanceMatrix.setUsage(DynamicDrawUsage);
  object.renderOrder = 2;
  object.count = 0;
  const flying = Array.from({ length: NUMBERS }, () => ({
    age: SECONDS,
    text: "",
    from: new Vector3(),
  }));
  const matrix = new Matrix4();
  let next = 0;

  return {
    object,
    add(value, from) {
      // Drawn with the first number, when the fonts of the page are sure to be there.
      material.uniforms.map!.value ??= atlas();
      const it = flying[next++ % NUMBERS]!;
      it.age = 0;
      it.text = String(Math.min(value, 10 ** DIGITS - 1));
      it.from.copy(from);
    },
    update(dt) {
      let n = 0;
      for (const it of flying) {
        if (it.age >= SECONDS) continue;
        it.age += dt;
        const k = Math.min(1, it.age / SECONDS);
        const gone = 1 - (1 - k) ** 3;
        const x = it.from.x * (1 - 0.3 * gone);
        const y = it.from.y + 0.2 + 0.5 * gone;
        const z = it.from.z + (FAR - it.from.z) * gone;
        const show = Math.min(1, k * 8) * (1 - Math.max(0, k - 0.6) / 0.4);
        for (let i = 0; i < it.text.length; i++, n++) {
          const along = (i - (it.text.length - 1) / 2) * WIDE * 0.92;
          object.setMatrixAt(n, matrix.makeTranslation(x + along, y, z));
          glyph.setXY(n, it.text.charCodeAt(i) - 48, show);
        }
      }
      object.count = n;
      object.instanceMatrix.needsUpdate = glyph.needsUpdate = true;
    },
    clear() {
      for (const it of flying) it.age = SECONDS;
      object.count = 0;
    },
  };
}
