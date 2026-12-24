import type { Builder } from "./builder";
import { graded, seeded, softBox, steps, surface } from "./geometry";
import { CEILING, CORNER, FAR_LENGTH, FAR_YAW, onFarWall, RUG, WINDOW } from "./layout";

const PLASTER = 0xa08781;
const FRAME = 0x6e4a35;
const BEAM = 0x54382a;

function floor(builder: Builder): void {
  const random = seeded(7);
  const boards = [0x6e4c3a, 0x5f402f, 0x7b5844, 0x664737, 0x755140];
  for (let x = -2.6; x < 2.65; ) {
    const width = 0.17 + random() * 0.07;
    let z = -3.45 - random() * 0.8;
    while (z < 1.3) {
      const length = 1.1 + random() * 1.3;
      const from = Math.max(z, -3.45);
      const to = Math.min(z + length, 1.3);
      z += length;
      if (to - from < 0.05) continue;
      const us = [0, 0.007, width - 0.007, width];
      const vs = graded([0, to - from], 3, 0.007);
      const board = surface(us, vs, (u, v, position, normal) => {
        const edge = u === 0 || u === width || v === 0 || v === to - from;
        position.set(x + u, edge ? -0.004 : 0, from + (to - from) - v);
        normal.set(0, 1, 0);
      });
      builder.add(board, {
        color: boards[Math.floor(random() * boards.length)]!,
        texture: "wood",
        grainTurn: true,
        lit: 0.017,
        chart: "floor",
        shade: (p) => (p.y < -0.001 ? 0.45 : 1),
      });
    }
    x += width;
  }
}

/** A round braided rug: a gently domed disc. Its bands and braids are drawn by its shader, smooth at any distance. */
function rug(builder: Builder): void {
  const around = steps(0, Math.PI * 2, Math.PI / 48);
  const rows = [0, 0.3, 0.6, 0.9, RUG.radius - 0.03, RUG.radius];
  const disc = surface(around, rows, (angle, r, position, normal) => {
    // A hand-braided rug is never a true circle.
    const wobble = 1 + 0.012 * Math.sin(angle * 3 + 1) + 0.006 * Math.sin(angle * 7);
    position.set(
      RUG.x + Math.cos(angle) * r * wobble,
      r < RUG.radius ? 0.012 : 0.002,
      RUG.z + Math.sin(angle) * r * wobble,
    );
    normal.set(0, 1, 0);
  });
  // The colour here is only what the rug reflects in the bake; the shader paints over it.
  builder.add(disc, { color: 0x9a8490, texture: "wool", lit: 0.012, chart: "rug", surface: "rug" });
}

type Point = readonly [number, number];
export function wall(builder: Builder, a: Point, b: Point, color: number, holes = false): void {
  const length = Math.hypot(b[0] - a[0], b[1] - a[1]);
  const dx = (b[0] - a[0]) / length;
  const dz = (b[1] - a[1]) / length;
  const us = holes ? [0, WINDOW.u0, WINDOW.u1, length] : [0, length];
  const vs = holes ? [0, WINDOW.y0, WINDOW.y1, CEILING] : [0, CEILING];
  const open = (i: number, j: number): boolean => !(holes && i === 1 && j === 1);
  const plane = surface(
    us,
    vs,
    (u, v, position, normal) => {
      position.set(a[0] + dx * u, v, a[1] + dz * u);
      normal.set(-dz, 0, dx);
    },
    open,
  );
  builder.add(plane, { color, texture: "plaster", lit: holes ? 0.018 : 0.025 });
}

function casement(builder: Builder): void {
  const { u0, u1, y0, y1, depth } = WINDOW;
  const bar = (
    u: number,
    y: number,
    inward: number,
    w: number,
    h: number,
    d: number,
    color: number,
    radius = 0.014,
  ): void => {
    const [x, z] = onFarWall(u, inward);
    builder.add(softBox(w, h, d, radius, 2), {
      color,
      texture: "wood",
      at: [x, y, z],
      turn: [0, FAR_YAW, 0],
      lit: 0.012,
    });
  };
  const mid = (u0 + u1) / 2;
  const wide = u1 - u0;
  const tall = y1 - y0;
  // Reveal through the wall, then casing and a deep sill proud of it.
  bar(u0 - 0.02, (y0 + y1) / 2, -depth / 2, 0.04, tall, depth, PLASTER, 0.006);
  bar(u1 + 0.02, (y0 + y1) / 2, -depth / 2, 0.04, tall, depth, PLASTER, 0.006);
  bar(mid, y1 + 0.02, -depth / 2, wide + 0.08, 0.04, depth, PLASTER, 0.006);
  bar(mid, y0 - 0.028, -depth / 2 + 0.07, wide + 0.18, 0.056, depth + 0.15, FRAME, 0.022);
  bar(u0 - 0.035, (y0 + y1) / 2, 0.012, 0.07, tall + 0.1, 0.035, FRAME);
  bar(u1 + 0.035, (y0 + y1) / 2, 0.012, 0.07, tall + 0.1, 0.035, FRAME);
  bar(mid, y1 + 0.047, 0.014, wide + 0.18, 0.08, 0.045, FRAME, 0.018);
  bar(mid, y0 - 0.09, 0.01, wide + 0.1, 0.07, 0.025, FRAME);
  // The closed sashes are separate moving objects; these stand in for them in the moonlight.
  const ghost = (u: number, y: number, w: number, h: number): void => {
    const [x, z] = onFarWall(u, -0.1);
    builder.add(softBox(w, h, 0.03, 0.005, 2), {
      color: FRAME,
      at: [x, y, z],
      turn: [0, FAR_YAW, 0],
      ghost: true,
    });
  };
  ghost(mid, (y0 + y1) / 2, 0.075, tall);
  ghost(mid, y0 + tall * 0.58, wide, 0.03);
}

export function shell(builder: Builder): void {
  floor(builder);
  rug(builder);
  const { farLeft, farRight, nearLeft, nearRight } = CORNER;
  wall(builder, farLeft, farRight, PLASTER, true);
  wall(builder, farRight, nearRight, 0x9d8884);
  wall(builder, nearRight, nearLeft, 0x8f7c7a);
  wall(builder, nearLeft, farLeft, 0x8d7b7b);
  const ceiling = surface([-2.6, 2.7], [-3.45, 1.3], (x, z, position, normal) => {
    position.set(x, CEILING, z);
    normal.set(0, -1, 0);
  });
  builder.add(ceiling, { color: 0x8c7a74, texture: "plaster", lit: 0.045 });
  // Dark beams give the ceiling depth and the lamp something to hang from.
  for (const [z, turn] of [
    [-2.45, 0.012],
    [-0.8, -0.008],
    [0.6, 0.01],
  ] as const) {
    builder.add(softBox(5.4, 0.13, 0.15, 0.025, 2), {
      color: BEAM,
      texture: "wood",
      at: [0.04, CEILING - 0.065, z],
      turn: [0, turn, 0],
      lit: 0.03,
    });
  }
  // Skirting boards hide the seams and give the walls a foot.
  for (const [a, b] of [
    [farLeft, farRight],
    [farRight, nearRight],
    [nearRight, nearLeft],
    [nearLeft, farLeft],
  ]) {
    const dx = b![0] - a![0];
    const dz = b![1] - a![1];
    builder.add(softBox(Math.hypot(dx, dz), 0.09, 0.03, 0.012, 2), {
      color: 0x4a3228,
      texture: "wood",
      at: [(a![0] + b![0]) / 2, 0.045, (a![1] + b![1]) / 2],
      turn: [0, -Math.atan2(dz, dx), 0],
    });
  }
  casement(builder);
  if (FAR_LENGTH < WINDOW.u1) throw new Error("window does not fit the far wall");
}
