/** Real shapes: a swept rounded frame, and soft slabs for patches and tags. Input in millimetres. */
import { BufferGeometry, Float32BufferAttribute } from "three";
import { FRAME } from "./style";

/** Cross section of the frame: [millimetres in from the outer edge, height above the felt]. */
const PROFILE: readonly [number, number][] = [
  [FRAME, -1],
  [FRAME, 2.2],
  [FRAME - 1.2, 3.8],
  [FRAME - 3.2, 4.6],
  [4, 4.8],
  [1.6, 3.8],
  [0.3, 1.8],
  [0, -0.5],
  [0, -7],
  [1.4, -8],
];
const RADIUS = 15;
const ARC = 8;

const frames = new Map<string, { geometry: BufferGeometry; users: number }>();

function sweep(width: number, height: number): BufferGeometry {
  // The outline, counter clockwise: corner centre and outward direction of every step.
  const path: { cx: number; cy: number; nx: number; ny: number }[] = [];
  const corners: [number, number][] = [
    [1, 1],
    [-1, 1],
    [-1, -1],
    [1, -1],
  ];
  corners.forEach(([sx, sy], quarter) => {
    for (let i = 0; i <= ARC; i++) {
      const angle = ((quarter + i / ARC) * Math.PI) / 2;
      path.push({
        cx: sx * (width / 2 - RADIUS),
        cy: sy * (height / 2 - RADIUS),
        nx: Math.cos(angle),
        ny: Math.sin(angle),
      });
    }
  });
  path.push(path[0]!);

  const position: number[] = [];
  const normal: number[] = [];
  const uv: number[] = [];
  const colour: number[] = [];
  const index: number[] = [];
  let across = 0;
  PROFILE.forEach(([inset, z], i) => {
    const before = PROFILE[Math.max(0, i - 1)]!;
    const after = PROFILE[Math.min(PROFILE.length - 1, i + 1)]!;
    across += Math.hypot(inset - before[0], z - before[1]);
    // Exterior normal in the (outward, up) plane.
    const out = before[1] - after[1];
    const up = before[0] - after[0];
    const length = Math.hypot(out, up) || 1;
    let along = 0;
    let px = 0;
    let py = 0;
    path.forEach((step, j) => {
      const r = RADIUS - inset;
      const x = step.cx + step.nx * r;
      const y = step.cy + step.ny * r;
      if (j) along += Math.hypot(x - px, y - py);
      [px, py] = [x, y];
      const n = [(step.nx * out) / length, (step.ny * out) / length, up / length] as const;
      position.push(x / 1000, y / 1000, z / 1000);
      normal.push(...n);
      uv.push(along / 240, across / 75);
      // The lamp catches the upper edge, the lower one stays deep.
      const light =
        0.95 + 1.1 * Math.max(0, n[1]) * (0.35 + 0.65 * n[2]) - 0.3 * Math.max(0, -n[1]);
      colour.push(light, light * 0.98, light * 0.94);
    });
  });
  const ring = path.length;
  for (let i = 0; i < PROFILE.length - 1; i++) {
    for (let j = 0; j < ring - 1; j++) {
      const a = i * ring + j;
      const b = a + ring;
      index.push(a, b + 1, a + 1, a, b, b + 1);
    }
  }
  // The back board.
  const back = position.length / 3;
  for (const [x, y] of [
    [-1, -1],
    [1, -1],
    [1, 1],
    [-1, 1],
  ] as const) {
    position.push((x * (width / 2 - 2)) / 1000, (y * (height / 2 - 2)) / 1000, -0.0079);
    normal.push(0, 0, -1);
    uv.push(x, y);
    colour.push(0.5, 0.45, 0.42);
  }
  index.push(back, back + 2, back + 1, back, back + 3, back + 2);

  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
  geometry.setAttribute("normal", new Float32BufferAttribute(normal, 3));
  geometry.setAttribute("uv", new Float32BufferAttribute(uv, 2));
  geometry.setAttribute("color", new Float32BufferAttribute(colour, 3));
  geometry.setIndex(index);
  return geometry;
}

/** One geometry per size, shared; give it back with `releaseFrame`. */
export function frameGeometry(width: number, height: number): BufferGeometry {
  const key = `${Math.round(width)}x${Math.round(height)}`;
  let made = frames.get(key);
  if (!made) {
    made = { geometry: sweep(width, height), users: 0 };
    frames.set(key, made);
  }
  made.users++;
  return made.geometry;
}

export function releaseFrame(geometry: BufferGeometry): void {
  for (const [key, made] of frames) {
    if (made.geometry !== geometry || --made.users > 0) continue;
    geometry.dispose();
    frames.delete(key);
  }
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Slab extends Rect {
  /** Height of the underside and of the top, millimetres above the felt. */
  from: number;
  to: number;
  radius: number;
}

/** Where a slab's vertices landed, to sink it or light it later. */
export interface Range {
  start: number;
  end: number;
}

/**
 * Appends a soft-edged slab to the lists. Its top shows the same place of the canvas (which is
 * `width` by `height` millimetres, origin top left); its sides take the colour just inside the edge.
 */
export function appendSlab(
  lists: { position: number[]; uv: number[]; color: number[]; index: number[] },
  width: number,
  height: number,
  slab: Slab,
): Range {
  const { position, uv, color, index } = lists;
  const start = position.length / 3;
  const radius = Math.min(slab.radius, slab.w / 2, slab.h / 2);
  const bevel = Math.min(1.4, (slab.to - slab.from) * 0.5);
  const vertex = (x: number, y: number, z: number, light: number, u = x, v = y) => {
    position.push((x - width / 2) / 1000, (height / 2 - y) / 1000, z / 1000);
    uv.push(u / width, 1 - v / height);
    color.push(light, light, light);
    return position.length / 3 - 1;
  };

  // Columns across: dense in the corners, and fine enough in between to fill from the left.
  const corner = [0, 0.04, 0.13, 0.29, 0.5, 0.75, 1].map((t) => t * radius);
  const columns = [
    ...corner,
    ...Array.from({ length: 23 }, (_, i) => radius + ((i + 1) / 24) * (slab.w - 2 * radius)),
    ...corner.map((c) => slab.w - c).reverse(),
  ];
  const edge = (x: number) => {
    const into = Math.max(0, radius - Math.min(x, slab.w - x));
    return radius - Math.sqrt(Math.max(0, radius * radius - into * into));
  };

  // The top, inset by the bevel.
  const shrink = (x: number) => bevel + (x * (slab.w - 2 * bevel)) / slab.w;
  const tops = columns.map((x) => {
    const gap = edge(x) * (1 - (2 * bevel) / slab.h) + bevel;
    return [
      vertex(slab.x + shrink(x), slab.y + gap, slab.to, 1.06),
      vertex(slab.x + shrink(x), slab.y + slab.h - gap, slab.to, 0.98),
    ] as const;
  });
  for (let i = 1; i < tops.length; i++) {
    const [a, b] = tops[i - 1]!;
    const [c, d] = tops[i]!;
    index.push(a, b, d, a, d, c);
  }

  // The rim, clockwise on the canvas: along the top edge rightwards, back along the bottom.
  const rim = [
    ...columns.map((x) => [x, edge(x)] as const),
    ...[...columns].reverse().map((x) => [x, slab.h - edge(x)] as const),
  ];
  const inward = (v: number, size: number) => Math.min(size - 2.5, Math.max(2.5, v));
  const rings = [
    { z: slab.to, scale: 1, light: 1 },
    { z: slab.to - bevel, scale: 0, light: 0.82 },
    { z: slab.from, scale: 0, light: 0.45 },
  ].map(({ z, scale, light }) =>
    rim.map(([x, y]) => {
      const ox = scale ? shrink(x) : x;
      const oy = scale ? bevel + (y * (slab.h - 2 * bevel)) / slab.h : y;
      // Upper flanks catch the lamp.
      const lit = y < slab.h / 2 ? light * 1.22 : light * 0.82;
      return vertex(
        slab.x + ox,
        slab.y + oy,
        z,
        lit,
        slab.x + inward(x, slab.w),
        slab.y + inward(y, slab.h),
      );
    }),
  );
  for (let ring = 0; ring < 2; ring++) {
    const upper = rings[ring]!;
    const lower = rings[ring + 1]!;
    for (let i = 0; i < rim.length; i++) {
      const j = (i + 1) % rim.length;
      index.push(upper[i]!, upper[j]!, lower[j]!, upper[i]!, lower[j]!, lower[i]!);
    }
  }
  return { start, end: position.length / 3 };
}
