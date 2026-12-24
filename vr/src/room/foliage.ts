/**
 * Fir needles: painted once on a canvas, hung on many small bent cards, lit in the shader
 * by the lamp, the fire, the window and the fairy lights around them. One draw call.
 */
import {
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  Color,
  DoubleSide,
  type IUniform,
  Mesh,
  ShaderMaterial,
  SRGBColorSpace,
  Vector3,
} from "three";
import { seeded } from "./geometry";
import { COVERAGE } from "./glsl";
import { FIRE, FIREPLACE, LAMP, onHearth, TREE } from "./layout";
import { treeLights } from "./tree-shape";

function needles(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = 256;
  canvas.height = 512;
  const g = canvas.getContext("2d")!;
  const random = seeded(52);
  const twig = (x0: number, y0: number, x1: number, y1: number, length: number): void => {
    const run = Math.hypot(x1 - x0, y1 - y0);
    const along = Math.atan2(y1 - y0, x1 - x0);
    for (let s = 0; s < run; s += 4.2) {
      const x = x0 + Math.cos(along) * s;
      const y = y0 + Math.sin(along) * s;
      for (const side of [-1, 1]) {
        const a = along + side * (0.75 + random() * 0.45);
        const reach = length * (0.7 + random() * 0.5) * (1 - (s / run) * 0.45);
        const tone = 165 + Math.floor(random() * 90);
        g.strokeStyle = `rgb(${tone},${tone},${tone})`;
        g.lineWidth = 3.4 + random() * 1.6;
        g.beginPath();
        g.moveTo(x, y);
        g.lineTo(x + Math.cos(a) * reach, y + Math.sin(a) * reach);
        g.stroke();
      }
    }
    g.strokeStyle = "rgb(105,105,105)";
    g.lineWidth = 4;
    g.beginPath();
    g.moveTo(x0, y0);
    g.lineTo(x1, y1);
    g.stroke();
  };
  g.lineCap = "round";
  twig(128, 510, 128, 40, 46);
  for (let i = 0; i < 4; i++) {
    const y = 430 - i * 95;
    for (const side of [-1, 1]) twig(128, y, 128 + side * (88 - i * 14), y - 80 + i * 6, 30);
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

interface Cards {
  position: number[];
  uv: number[];
  color: number[];
  light: number[];
  sway: number[];
  index: number[];
}

/** One sprig from `base` along `out`, spread across `side`, its tip curling by `curl` metres. */
function sprig(
  cards: Cards,
  base: Vector3,
  out: Vector3,
  side: Vector3,
  length: number,
  width: number,
  curl: number,
  color: Color,
  solid: number,
  phase: number,
  spill: (p: Vector3, into: Color) => Color,
): void {
  const start = cards.position.length / 3;
  const p = new Vector3();
  const lit = new Color();
  const dark = color.clone().multiplyScalar(solid);
  for (let row = 0; row <= 2; row++) {
    const t = row / 2;
    for (const across of [-1, 1]) {
      p.copy(base)
        .addScaledVector(out, length * t)
        .addScaledVector(side, across * width * 0.5);
      p.y += curl * t * t;
      cards.position.push(p.x, p.y, p.z);
      cards.uv.push(across * 0.5 + 0.5, t);
      const tint = row === 0 ? dark : color;
      cards.color.push(tint.r, tint.g, tint.b);
      spill(p, lit);
      cards.light.push(lit.r, lit.g, lit.b);
      cards.sway.push(t * length * 4, phase);
    }
  }
  for (let row = 0; row < 2; row++) {
    const a = start + row * 2;
    cards.index.push(a, a + 1, a + 3, a, a + 3, a + 2);
  }
}

/** Fairy lights warm the needles around them. */
function spilled(p: Vector3, into: Color): Color {
  into.setRGB(0, 0, 0);
  for (const light of treeLights()) {
    const d = (p.x - light.at.x) ** 2 + (p.y - light.at.y) ** 2 + (p.z - light.at.z) ** 2;
    if (d > 0.05) continue;
    const amount = 0.00042 / (d + 0.0011);
    into.r += light.color.r * amount;
    into.g += light.color.g * amount;
    into.b += light.color.b * amount;
  }
  return into;
}

function tree(cards: Cards): void {
  const random = seeded(91);
  const base = new Vector3();
  const out = new Vector3();
  const side = new Vector3();
  const tilt = new Vector3();
  const up = new Vector3(0, 1, 0);
  const tiers = 17;
  for (let i = 0; i < tiers; i++) {
    const k = i / (tiers - 1);
    const y = 0.4 + k * (TREE.height - 0.5);
    const radius = TREE.radius * (1 - k * 0.86);
    const count = Math.round(7 + 9 * (1 - k));
    for (let j = 0; j < count; j++) {
      const around = (j / count) * Math.PI * 2 + i * 0.83 + random() * 0.35;
      const length = radius * (0.82 + random() * 0.3);
      const droop = -0.42 - random() * 0.3 + k * 0.7;
      out.set(
        Math.cos(around) * Math.cos(droop),
        Math.sin(droop),
        Math.sin(around) * Math.cos(droop),
      );
      side.crossVectors(out, up).normalize();
      tilt.crossVectors(side, out).normalize();
      // Each branch is rolled its own way, and every other one is crossed, so none reads as a flat card.
      const roll = (random() - 0.5) * 1.3;
      base.set(TREE.x, y + (random() - 0.5) * 0.07, TREE.z).addScaledVector(out, 0.02);
      const green = new Color(0x3f6a49)
        .lerp(new Color(0x2a5247), random())
        .multiplyScalar(0.85 + random() * 0.35);
      const lean = side
        .clone()
        .multiplyScalar(Math.cos(roll))
        .addScaledVector(tilt, Math.sin(roll));
      sprig(
        cards,
        base,
        out,
        lean,
        length,
        length * 0.62 + 0.03,
        length * 0.24,
        green,
        0.3,
        around,
        spilled,
      );
      if (j % 2 === 0) {
        const cross = tilt
          .clone()
          .multiplyScalar(Math.cos(roll))
          .addScaledVector(side, -Math.sin(roll));
        sprig(
          cards,
          base,
          out,
          cross,
          length * 0.8,
          length * 0.45,
          length * 0.18,
          green,
          0.3,
          around + 1,
          spilled,
        );
      }
    }
  }
  // The leader at the very top.
  for (let j = 0; j < 6; j++) {
    const around = (j / 6) * Math.PI * 2;
    out.set(Math.cos(around) * 0.3, 0.95, Math.sin(around) * 0.3).normalize();
    side.crossVectors(out, up).normalize();
    base.set(TREE.x, TREE.height - 0.2, TREE.z);
    sprig(cards, base, out, side, 0.2, 0.09, 0, new Color(0x3f6a49), 0.6, around, spilled);
  }
}

/** A heavy swag of fir along the front of the mantel. */
function garland(cards: Cards): void {
  const random = seeded(17);
  const out = new Vector3();
  const side = new Vector3();
  const up = new Vector3(0, 1, 0);
  const warm = (p: Vector3, into: Color): Color =>
    into.setRGB(0.05, 0.028, 0.008).multiplyScalar(1 + Math.sin(p.x * 31) * 0.5);
  const half = FIREPLACE.width / 2 + 0.07;
  for (let i = 0; i < 92; i++) {
    const dx = -half + (i / 91) * half * 2;
    const ends = Math.max(0, Math.abs(dx) - half + 0.16);
    const sag = -Math.abs(Math.sin((dx / half) * Math.PI * 1.5)) * 0.045 - ends * 1.1;
    const base = new Vector3(
      ...onHearth(
        dx + (random() - 0.5) * 0.02,
        FIREPLACE.mantel - 0.022 + sag,
        FIREPLACE.depth + 0.195,
      ),
    );
    out
      .set(
        (random() - 0.5) * 1.6 + (ends > 0 ? 0 : 0.6),
        (random() - 0.55) * 1.1 - ends * 6,
        (random() - 0.3) * 0.7,
      )
      .normalize();
    side
      .crossVectors(out, up)
      .normalize()
      .applyAxisAngle(out, random() * Math.PI);
    const green = new Color(0x3c6647).lerp(new Color(0x567a4c), random() * 0.6);
    sprig(cards, base, out, side, 0.085 + random() * 0.05, 0.062, -0.012, green, 0.5, i, warm);
  }
}

export interface Foliage {
  mesh: Mesh;
  set(time: number, fire: number, lamp: number): void;
}

export function createFoliage(): Foliage {
  const cards: Cards = { position: [], uv: [], color: [], light: [], sway: [], index: [] };
  tree(cards);
  garland(cards);
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(cards.position), 3));
  geometry.setAttribute("uv", new BufferAttribute(new Float32Array(cards.uv), 2));
  geometry.setAttribute("color", new BufferAttribute(new Float32Array(cards.color), 3));
  geometry.setAttribute("spill", new BufferAttribute(new Float32Array(cards.light), 3));
  geometry.setAttribute("sway", new BufferAttribute(new Float32Array(cards.sway), 2));
  geometry.setIndex(cards.index);
  const uniforms: Record<"time" | "fire" | "lamp", IUniform<number>> = {
    time: { value: 0 },
    fire: { value: 1 },
    lamp: { value: 1 },
  };
  const material = new ShaderMaterial({
    uniforms: {
      ...uniforms,
      map: { value: needles() },
      fireAt: { value: new Vector3(FIRE.x, FIRE.y, FIRE.z) },
      lampAt: { value: new Vector3(LAMP.x, LAMP.y, LAMP.z) },
    },
    side: DoubleSide,
    ...COVERAGE,
    vertexShader: /* glsl */ `
      attribute vec3 color, spill;
      attribute vec2 sway;
      uniform float time, fire, lamp;
      uniform vec3 fireAt, lampAt;
      varying vec2 at;
      varying vec3 tint;
      void main() {
        at = uv;
        vec3 p = position;
        p.x += sin(time * 1.1 + sway.y * 3.0 + p.y * 4.0) * sway.x * 0.006;
        vec3 toFire = fireAt - p;
        vec3 toLamp = lampAt - p;
        float hearth = fire * 0.55 / (0.6 + dot(toFire, toFire) * 0.45);
        float above = lamp * 0.9 / (0.8 + dot(toLamp, toLamp) * 0.28);
        vec3 light = vec3(1.0, 0.72, 0.48) * above + vec3(1.0, 0.45, 0.16) * hearth + vec3(0.16, 0.2, 0.42);
        // The lights on the branches breathe, and so does what they throw on the needles.
        tint = color * light * 1.5 + spill * (0.8 + 0.2 * sin(time * 0.9 + p.y * 7.0));
        gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D map;
      varying vec2 at;
      varying vec3 tint;
      void main() {
        vec4 needle = texture2D(map, at);
        // Keeps the coverage of thin needles from fading away with distance.
        float alpha = (needle.a - 0.4) / max(fwidth(needle.a), 0.0001) + 0.5;
        if (alpha < 0.05) discard;
        gl_FragColor = vec4(tint * (0.45 + needle.r * 0.9), min(alpha, 1.0));
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
  const mesh = new Mesh(geometry, material);
  return {
    mesh,
    set(time, fire, lamp) {
      uniforms.time.value = time;
      uniforms.fire.value = fire;
      uniforms.lamp.value = lamp;
    },
  };
}
