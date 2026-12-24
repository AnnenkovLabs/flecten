import type { BufferGeometry } from "three";

/** One rectangle of lightmap: surfaces that share a flat projection. */
export interface Chart {
  parts: BufferGeometry[];
  /** Metres per texel. */
  texel: number;
  /** Also bake a second copy with the table gone. */
  away: boolean;
  /** Project straight down instead of along the average normal. */
  flat: boolean;
}
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
  away: boolean;
  parts: BufferGeometry[];
  uv: "lmUv" | "lmAway";
}
export interface Atlas {
  width: number;
  height: number;
  rects: Rect[];
}

const WIDTH = 1024;
const PAD = 3;
const PLANES = [
  [2, 1],
  [0, 2],
  [0, 1],
] as const;

/** Coordinates of every vertex in metres on the chart's plane, or the surface's own parameters. */
function flatten(part: BufferGeometry, flat: boolean): Float32Array {
  const own = part.getAttribute("chart");
  if (own && !flat) return own.array as Float32Array;
  const position = part.getAttribute("position");
  const normal = part.getAttribute("normal");
  let axis = 1;
  if (!flat) {
    const sum = [0, 0, 0];
    for (let i = 0; i < normal.count; i++) {
      sum[0]! += Math.abs(normal.getX(i));
      sum[1]! += Math.abs(normal.getY(i));
      sum[2]! += Math.abs(normal.getZ(i));
    }
    axis = sum.indexOf(Math.max(...sum));
  }
  const [a, b] = PLANES[axis]!;
  const out = new Float32Array(position.count * 2);
  for (let i = 0; i < position.count; i++) {
    out[i * 2] = position.getComponent(i, a);
    out[i * 2 + 1] = position.getComponent(i, b);
  }
  return out;
}

/** Shelf packing, deterministic, so the bake and the browser agree on every coordinate. */
export function packAtlas(charts: Chart[]): Atlas {
  const items = charts.flatMap((chart, order) => {
    const coords = chart.parts.map((part) => flatten(part, chart.flat));
    const min = [Infinity, Infinity];
    const max = [-Infinity, -Infinity];
    for (const list of coords) {
      for (let i = 0; i < list.length; i++) {
        min[i % 2] = Math.min(min[i % 2]!, list[i]!);
        max[i % 2] = Math.max(max[i % 2]!, list[i]!);
      }
    }
    const limit = WIDTH - PAD * 2;
    const texel = Math.max(chart.texel, (max[0]! - min[0]!) / (limit - 2), 0);
    const w = Math.max(3, Math.ceil((max[0]! - min[0]!) / texel) + 1);
    const h = Math.max(3, Math.ceil((max[1]! - min[1]!) / texel) + 1);
    const base = { chart, coords, min, texel, w, h };
    // The bake without the table only needs soft shade, so it is coarser.
    const away = chart.away
      ? [
          {
            ...base,
            texel: texel * 2,
            w: Math.ceil(w / 2) + 1,
            h: Math.ceil(h / 2) + 1,
            uv: "lmAway" as const,
            order: order + 0.5,
          },
        ]
      : [];
    return [{ ...base, uv: "lmUv" as const, order }, ...away];
  });
  items.sort((a, b) => b.h - a.h || a.order - b.order);
  let x = 0;
  let y = 0;
  let row = 0;
  const placed = items.map((item) => {
    if (x + item.w + PAD * 2 > WIDTH) {
      x = 0;
      y += row;
      row = 0;
    }
    const at = { x: x + PAD, y: y + PAD };
    x += item.w + PAD * 2;
    row = Math.max(row, item.h + PAD * 2);
    return { ...item, ...at };
  });
  const height = Math.ceil((y + row) / 4) * 4;
  const rects = placed.map((item): Rect => {
    item.chart.parts.forEach((part, p) => {
      const uv = part.getAttribute(item.uv);
      const list = item.coords[p]!;
      for (let i = 0; i < uv.count; i++) {
        uv.setXY(
          i,
          (item.x + 0.5 + (list[i * 2]! - item.min[0]!) / item.texel) / WIDTH,
          (item.y + 0.5 + (list[i * 2 + 1]! - item.min[1]!) / item.texel) / height,
        );
      }
    });
    return {
      x: item.x,
      y: item.y,
      w: item.w,
      h: item.h,
      away: item.uv === "lmAway",
      parts: item.chart.parts,
      uv: item.uv,
    };
  });
  // Charts without a second bake read the same texels either way.
  for (const chart of charts) {
    if (!chart.away)
      for (const part of chart.parts)
        (part.getAttribute("lmAway").array as Float32Array).set(
          part.getAttribute("lmUv").array as Float32Array,
        );
  }
  return { width: WIDTH, height, rects };
}
