/** The brick chimney breast, its hearth stones, grate, mantel, stockings and candles. All baked. */
import {
  BoxGeometry,
  BufferAttribute,
  BufferGeometry,
  CatmullRomCurve3,
  CylinderGeometry,
  SphereGeometry,
  TubeGeometry,
  Vector3,
} from "three";
import type { Builder, Look } from "./builder";
import { lathe, seeded, softBox, surface } from "./geometry";
import { CANDLES, CEILING, FAR_YAW, FIREPLACE, onHearth } from "./layout";

const { width, depth, open, floor, lintel, mantel } = FIREPLACE;
const BRICKS = [0x99513f, 0xa45d45, 0x87463a, 0xaa6b4e, 0x915243, 0x7d4541, 0xa0624a, 0x8b4f47];
/** Close to the bricks in tone, so the joints are soft shadows rather than a drawn grid. */
const MORTAR = 0x7a5346;
const TURN: [number, number, number] = [0, FAR_YAW, 0];

/** A flat rectangle in fireplace space, facing along `normal` (given in that space too). */
function panel(
  builder: Builder,
  xs: [number, number],
  ys: [number, number],
  outs: [number, number],
  normal: [number, number, number],
  look: Look,
): void {
  const flat = xs[0] === xs[1] ? "x" : ys[0] === ys[1] ? "y" : "z";
  const [us, vs] = flat === "x" ? [outs, ys] : flat === "y" ? [xs, outs] : [xs, ys];
  const facing = new Vector3(...normal).applyAxisAngle(new Vector3(0, 1, 0), FAR_YAW);
  const geometry = surface([...us], [...vs], (u, v, position, n) => {
    const [x, y, z] =
      flat === "x"
        ? onHearth(xs[0], v, u)
        : flat === "y"
          ? onHearth(u, ys[0], v)
          : onHearth(u, v, outs[0]);
    position.set(x, y, z);
    n.copy(facing);
  });
  // Turn the winding to match the normal, whichever way the two lists ran.
  const index = geometry.getIndex()!;
  const at = geometry.getAttribute("position");
  const [a, b, c] = [0, 1, 2].map((i) => new Vector3().fromBufferAttribute(at, index.getX(i))) as [
    Vector3,
    Vector3,
    Vector3,
  ];
  if (b.sub(a).cross(c.sub(a)).dot(facing) < 0) {
    for (let i = 0; i < index.count; i += 3) {
      const second = index.getX(i + 1);
      index.setX(i + 1, index.getX(i + 2));
      index.setX(i + 2, second);
    }
  }
  builder.add(geometry, look);
}

/** How black the chimney has gone above the opening: 0 clean to 1 sooted. */
function sootAt(dx: number, y: number): number {
  const up = y - lintel;
  if (up < -0.02) return 0;
  const spread = 0.26 + Math.max(0, up) * 0.35 + 0.05 * Math.sin(y * 31 + dx * 17);
  return Math.max(0, 1 - Math.abs(dx) / spread - Math.max(0, up) / 0.85) * 1.25;
}

/** One brick as a shallow frustum: five faces, soft edges that catch the light. */
function brick(w: number, h: number): BufferGeometry {
  const bevel = 0.013;
  const rise = 0.01;
  const back = [
    [-w / 2, -h / 2, 0],
    [w / 2, -h / 2, 0],
    [w / 2, h / 2, 0],
    [-w / 2, h / 2, 0],
  ];
  const front = [
    [-w / 2 + bevel, -h / 2 + bevel, rise],
    [w / 2 - bevel, -h / 2 + bevel, rise],
    [w / 2 - bevel, h / 2 - bevel, rise],
    [-w / 2 + bevel, h / 2 - bevel, rise],
  ];
  const faces = [
    front,
    ...[0, 1, 2, 3].map((i) => [back[i]!, back[(i + 1) % 4]!, front[(i + 1) % 4]!, front[i]!]),
  ];
  const position: number[] = [];
  const normal: number[] = [];
  const index: number[] = [];
  const edge = new Vector3();
  const other = new Vector3();
  faces.forEach((face, f) => {
    edge.fromArray(face[1]!).sub(other.fromArray(face[0]!));
    other.fromArray(face[2]!).sub(new Vector3().fromArray(face[0]!));
    const n = edge.cross(other).normalize();
    for (const corner of face) {
      position.push(...corner);
      normal.push(n.x, n.y, n.z);
    }
    index.push(f * 4, f * 4 + 1, f * 4 + 2, f * 4, f * 4 + 2, f * 4 + 3);
  });
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("normal", new BufferAttribute(new Float32Array(normal), 3));
  geometry.setIndex(index);
  return geometry;
}

/** Courses of bricks between `from` and `to`, staggered, skipping the fire opening. */
function courses(
  builder: Builder,
  from: number,
  to: number,
  place: (s: number, y: number) => [number, number, number],
  yaw: number,
  gap: (s0: number, s1: number, y: number) => [number, number][],
  front = false,
): void {
  const random = seeded(Math.round((yaw + 3) * 97));
  const tall = 0.074;
  for (let row = 0; row * tall < CEILING; row++) {
    const y = row * tall + tall / 2;
    for (let s = from - (row % 2 ? 0.105 : 0); s < to; s += 0.215) {
      for (const [s0, s1] of gap(Math.max(from, s), Math.min(to, s + 0.215), y)) {
        if (s1 - s0 < 0.035) continue;
        const color = BRICKS[Math.floor(random() * BRICKS.length)]!;
        const tint =
          (0.86 + random() * 0.26) * (front ? 1 - 0.55 * Math.min(1, sootAt((s0 + s1) / 2, y)) : 1);
        builder.add(brick(s1 - s0 - 0.011, Math.min(tall, CEILING - row * tall) - 0.011), {
          color,
          texture: "plaster",
          at: place((s0 + s1) / 2, y),
          turn: [0, yaw, (random() - 0.5) * 0.012],
          shade: () => tint,
        });
      }
    }
  }
}

function breast(builder: Builder): void {
  const half = width / 2;
  const mortar: Look = { color: MORTAR, texture: "plaster", lit: 0.016 };
  panel(builder, [-half, -open / 2], [0, CEILING], [depth, depth], [0, 0, 1], mortar);
  panel(builder, [open / 2, half], [0, CEILING], [depth, depth], [0, 0, 1], mortar);
  panel(builder, [-open / 2, open / 2], [lintel, CEILING], [depth, depth], [0, 0, 1], mortar);
  panel(builder, [-open / 2, open / 2], [0, floor], [depth, depth], [0, 0, 1], mortar);
  for (const side of [-1, 1])
    panel(builder, [side * half, side * half], [0, CEILING], [0, depth], [side, 0, 0], mortar);

  // Soot inside: back, cheeks, floor and throat.
  const soot: Look = { color: 0x5a3a31, texture: "plaster", lit: 0.016 };
  panel(builder, [-open / 2, open / 2], [floor, lintel], [0.035, 0.035], [0, 0, 1], soot);
  for (const side of [-1, 1])
    panel(
      builder,
      [side * (open / 2), side * (open / 2)],
      [floor, lintel],
      [0.035, depth],
      [-side, 0, 0],
      soot,
    );
  panel(builder, [-open / 2, open / 2], [floor, floor], [0.035, depth], [0, 1, 0], {
    ...soot,
    color: 0x4a3330,
  });
  panel(builder, [-open / 2, open / 2], [lintel, lintel], [0.035, depth], [0, -1, 0], soot);

  courses(
    builder,
    -half,
    half,
    (s, y) => onHearth(s, y, depth),
    FAR_YAW,
    (s0, s1, y) => {
      if (y < floor || y > lintel + 0.11) return [[s0, s1]];
      return [
        [s0, Math.min(s1, -open / 2 - 0.004)],
        [Math.max(s0, open / 2 + 0.004), s1],
      ];
    },
    true,
  );
  for (const side of [-1, 1]) {
    courses(
      builder,
      0,
      depth,
      (s, y) => onHearth(side * half, y, s),
      FAR_YAW + (side * Math.PI) / 2,
      (s0, s1) => [[s0, s1]],
    );
  }
  // Bricks on end make the lintel.
  const random = seeded(12);
  for (let dx = -open / 2 + 0.037; dx < open / 2; dx += 0.0736) {
    const shade = 1 - 0.55 * Math.min(1, sootAt(dx, lintel + 0.064));
    builder.add(brick(0.062, 0.115), {
      color: BRICKS[Math.floor(random() * BRICKS.length)]!,
      texture: "plaster",
      at: onHearth(dx, lintel + 0.064, depth + 0.004),
      turn: TURN,
      shade: () => shade,
    });
  }
}

function hearth(builder: Builder): void {
  const random = seeded(8);
  const stones = [-0.66, -0.335, 0, 0.34, 0.665];
  for (const dx of stones) {
    const tint = 0.9 + random() * 0.18;
    builder.add(softBox(0.322, 0.055, 0.36, 0.014, 0.16), {
      color: 0x8b7775,
      texture: "plaster",
      lit: 0.01,
      at: onHearth(dx, 0.028, depth + 0.18),
      turn: TURN,
      shade: () => tint,
    });
  }
}

/** Iron grate and two andirons with brass knobs. */
function grate(builder: Builder): void {
  const iron: Look = { color: 0x39323a };
  const bar = (w: number, h: number, d: number, dx: number, y: number, out: number): void =>
    builder.add(softBox(w, h, d, 0.004, 1), { ...iron, at: onHearth(dx, y, out), turn: TURN });
  for (let i = -3; i <= 3; i++) bar(0.016, 0.016, 0.2, i * 0.085, floor + 0.05, 0.18);
  for (const out of [0.085, 0.275]) bar(0.6, 0.018, 0.018, 0, floor + 0.035, out);
  for (const side of [-1, 1]) {
    bar(0.028, 0.2, 0.028, side * 0.33, floor + 0.1, depth - 0.005);
    bar(0.028, 0.028, 0.2, side * 0.33, floor + 0.035, 0.2);
    builder.add(new SphereGeometry(0.026, 10, 8), {
      color: 0xc99a55,
      at: onHearth(side * 0.33, floor + 0.22, depth - 0.005),
    });
  }
}

function beam(builder: Builder): void {
  const wood: Look = { color: 0x7a4c2e, texture: "wood" };
  builder.add(softBox(width + 0.18, 0.07, 0.24, 0.022, 0.14), {
    ...wood,
    lit: 0.011,
    at: onHearth(0, mantel - 0.035, depth + 0.08),
    turn: TURN,
  });
  builder.add(softBox(width + 0.08, 0.03, 0.17, 0.01, 0.2), {
    ...wood,
    at: onHearth(0, mantel - 0.085, depth + 0.06),
    turn: TURN,
  });
}

/** A knitted stocking: a soft tube bent at the heel, with a cuff, a heel patch and a toe. */
function stocking(builder: Builder, dx: number, color: number, trim: number, swing: number): void {
  const out = depth + 0.225;
  const at = (x: number, y: number): Vector3 =>
    new Vector3(...onHearth(dx + x, mantel - 0.085 + y, out));
  const curve = new CatmullRomCurve3([
    at(0, 0),
    at(swing * 0.2, -0.1),
    at(swing * 0.4, -0.17),
    at(0.035 + swing, -0.215),
    at(0.095 + swing, -0.228),
  ]);
  const tube = new TubeGeometry(curve, 16, 0.043, 12);
  // Flat knitting: squash it towards the wall plane.
  const p = tube.getAttribute("position");
  for (let i = 0; i < p.count; i++) p.setZ(i, at(0, 0).z + (p.getZ(i) - at(0, 0).z) * 0.55);
  tube.computeVertexNormals();
  builder.add(tube, {
    color,
    texture: "wool",
    shade: (v) => (Math.floor(v.y * 46) % 3 === 0 ? 1.18 : 1),
  });
  const toe = curve.getPoint(1);
  builder.add(new SphereGeometry(0.043, 12, 8).scale(1, 1, 0.55), {
    color: trim,
    texture: "wool",
    at: [toe.x, toe.y, toe.z],
  });
  const heel = curve.getPoint(0.66);
  builder.add(new SphereGeometry(0.038, 10, 8).scale(1, 1, 0.66), {
    color: trim,
    texture: "wool",
    at: [heel.x - 0.012, heel.y - 0.012, heel.z],
  });
  builder.add(new CylinderGeometry(0.05, 0.047, 0.052, 14, 3).scale(1, 1, 0.6), {
    color: trim,
    texture: "wool",
    at: onHearth(dx, mantel - 0.105, out),
    shade: (v) => 1 + 0.16 * Math.sin(Math.atan2(v.z, v.x) * 14),
  });
}

function candles(builder: Builder): void {
  CANDLES.forEach(([dx, tip], i) => {
    const tall = tip - mantel - 0.035;
    const out = depth + 0.1 + i * 0.045;
    builder.add(
      lathe(
        [
          [0, 0],
          [0.04, 0],
          [0.043, 0.012],
          [0.02, 0.018],
          [0.016, 0.03],
          [0, 0.03],
        ],
        20,
      ),
      { color: 0xc99a55, at: onHearth(dx, mantel, out) },
    );
    builder.add(
      lathe(
        [
          [0.021, 0],
          [0.022, tall - 0.012],
          [0.019, tall],
          [0.008, tall - 0.006],
          [0, tall - 0.005],
        ],
        18,
      ),
      {
        color: 0xe8ddc4,
        at: onHearth(dx, mantel + 0.024, out),
        shade: (v) => 1 + Math.max(0, v.y - tall + 0.05) * 5,
      },
    );
    builder.add(new BoxGeometry(0.0025, 0.016, 0.0025), {
      color: 0x2b2024,
      at: onHearth(dx, mantel + 0.024 + tall, out),
    });
  });
}

export function fireplace(builder: Builder): void {
  breast(builder);
  hearth(builder);
  grate(builder);
  beam(builder);
  stocking(builder, -0.34, 0xb8463c, 0xeadfca, -0.012);
  stocking(builder, 0.02, 0x6f9a68, 0xeadfca, 0.008);
  stocking(builder, 0.38, 0x7f6ab5, 0xeadfca, 0);
  candles(builder);
}
