// What never moves beyond the deck: the slope, the village far below, the hills and the teammate's mound.
import {
  BoxGeometry,
  BufferGeometry,
  ConeGeometry,
  CylinderGeometry,
  Float32BufferAttribute,
  LatheGeometry,
  PlaneGeometry,
  SplineCurve,
  Vector2,
  Vector3,
} from "three";
import { seeded } from "../../room/geometry";
import { painted } from "./paint";

/** Where the teammate dances: the top of its mound. */
export const MOUND = new Vector3(1.75, 0.46, -2.4);

const smooth = (k: number): number => {
  const t = Math.max(0, Math.min(1, k));
  return t * t * (3 - 2 * t);
};

/** Soft bumps, no seams needed: two sines that never agree. */
const bumps = (x: number, z: number): number =>
  Math.sin(x * 0.41 + Math.sin(z * 0.23) * 1.7) * Math.sin(z * 0.31 + x * 0.11) +
  0.5 * Math.sin(x * 0.93 + z * 0.77);

/** Height of the snow: level under the deck and the track, falling away to the village beside them. */
export function ground(x: number, z: number): number {
  const side = smooth((Math.abs(x) - 1.9) / 7.5);
  const behind = smooth((z - 1.4) / 7) * (1 - side);
  const far = smooth((-z - 70) / 12);
  return -0.07 - side * (6.8 + bumps(x, z) * 1.1) - behind * 3.5 - far * 7;
}

function slope(windows: readonly Vector3[]): BufferGeometry {
  const geometry = new PlaneGeometry(1, 1, 40, 44);
  const at = geometry.getAttribute("position");
  for (let i = 0; i < at.count; i++) {
    // Fine under the deck, wide far to the sides.
    const u = ((i % 41) / 40) * 2 - 1;
    const x = Math.sign(u) * Math.abs(u) ** 1.7 * 48;
    // Rows run towards the person, which keeps the faces upward.
    const z = (Math.floor(i / 41) / 44) * 108 - 84;
    at.setXYZ(i, x, ground(x, z), z);
  }
  const snow = painted(geometry, 0x52618c);
  // Drifts: patches of lighter and darker snow, deeper blue the further down it lies.
  const p = snow.getAttribute("position");
  const tone = snow.getAttribute("color");
  for (let i = 0; i < p.count; i++) {
    const drift = 0.86 + 0.14 * bumps(p.getX(i) * 2.3, p.getZ(i) * 1.7);
    const deep = 1 - 0.45 * smooth(-p.getY(i) / 6);
    // The windows spill warm light onto the snow round each house.
    let warm = 0;
    for (const w of windows) {
      const d = (w.x - p.getX(i)) ** 2 + (w.z - p.getZ(i)) ** 2;
      if (d < 30) warm += Math.exp(-d / 5);
    }
    warm = Math.min(1, warm);
    tone.setXYZ(
      i,
      tone.getX(i) * drift * deep + 0.2 * warm,
      tone.getY(i) * drift * deep + 0.09 * warm,
      tone.getZ(i) * drift * (0.45 + 0.55 * deep),
    );
  }
  return snow;
}

/** A heap of snow that was thrown there: no two bumps alike. */
function heap(geometry: BufferGeometry, rough: number): BufferGeometry {
  const at = geometry.getAttribute("position");
  for (let i = 0; i < at.count; i++) {
    const x = at.getX(i);
    const z = at.getZ(i);
    const k = 1 + rough * bumps(x * 5, z * 2.2);
    at.setXYZ(i, x * k, at.getY(i) * k, z);
  }
  return geometry;
}

/** A cottage with snow on its roof and light in its windows, facing back up the slope. */
function cottage(
  into: BufferGeometry[],
  x: number,
  z: number,
  yaw: number,
  size: number,
  lit: number,
  glows: Vector3[],
): void {
  const y = ground(x, z);
  const place = (g: BufferGeometry): BufferGeometry => g.rotateY(yaw).translate(x, y, z);
  const w = 1.9 * size;
  const h = 1.1 * size;
  const d = 1.5 * size;
  into.push(painted(place(new BoxGeometry(w, h, d).translate(0, h / 2, 0)), 0x4a332e));
  const roof = new ConeGeometry(1, 0.85 * size, 4, 1, true)
    .rotateY(Math.PI / 4)
    .scale(w * 0.84, 1, d * 0.88)
    .translate(0, h + 0.42 * size, 0);
  into.push(painted(place(roof), 0xc7d4f2));
  const window_ = (dx: number, dz: number, turn: number): void => {
    const pane = new PlaneGeometry(0.4 * size, 0.46 * size)
      .rotateY(turn)
      .translate(dx, h * 0.48, dz);
    into.push(painted(place(pane), lit, 1));
  };
  window_(-w * 0.24, d / 2 + 0.02, 0);
  window_(w * 0.24, d / 2 + 0.02, 0);
  window_(w / 2 + 0.02, 0, Math.PI / 2);
  window_(-w / 2 - 0.02, 0, -Math.PI / 2);
  glows.push(new Vector3(x, y + h * 0.55, z));
  into.push(
    painted(
      place(new BoxGeometry(0.22, 0.6, 0.22).translate(w * 0.25, h + 0.5 * size, 0)),
      0x2c2430,
    ),
  );
}

function village(into: BufferGeometry[], glows: Vector3[]): void {
  const random = seeded(31);
  // Two hamlets below the sides, a few lights far ahead and one or two behind.
  const spots: Array<[number, number]> = [];
  for (const [cx, cz, count, spreadX, spreadZ] of [
    [-13, -14, 9, 7, 12],
    [14, -24, 10, 8, 14],
    [-18, -46, 7, 10, 14],
    [21, -52, 6, 10, 14],
    [-15, 9, 4, 8, 8],
    [13, 12, 3, 8, 8],
    [-31, -26, 6, 10, 10],
    [30, -30, 6, 10, 10],
    [-28, -62, 5, 9, 9],
  ] as const) {
    for (let i = 0; i < count; i++) {
      const x = cx + (random() - 0.5) * spreadX * 1.6;
      const z = cz + (random() - 0.5) * spreadZ * 1.4;
      if (spots.some(([a, b]) => Math.hypot(a - x, b - z) < 2.9)) continue;
      spots.push([x, z]);
    }
  }
  for (const [x, z] of spots) {
    const tone = random();
    cottage(
      into,
      x,
      z,
      (random() - 0.5) * 1.2,
      0.8 + random() * 0.45,
      tone < 0.6 ? 0xffb457 : tone < 0.85 ? 0xffd89a : 0xff9a3c,
      glows,
    );
  }
  // A chapel with a lit window under its spire.
  const y = ground(-12, -28);
  into.push(painted(new BoxGeometry(1.6, 3.4, 1.6).translate(-12, y + 1.7, -28), 0x5a4038));
  into.push(
    painted(
      new ConeGeometry(1.35, 2.6, 4, 1, true).rotateY(Math.PI / 4).translate(-12, y + 4.7, -28),
      0xc7d4f2,
    ),
  );
  into.push(painted(new PlaneGeometry(0.5, 0.9).translate(-12, y + 2, -27.18), 0xffc26b, 1));
}

/** Three ranges of hills, each a ring round the deck; the lowest in the middle of the view. */
function hills(into: BufferGeometry[]): void {
  for (const [radius, base, height, colour, seed] of [
    [62, 0.6, 5.5, 0x223560, 1],
    [76, 2.2, 8.5, 0x2c4272, 2],
    [92, 4.5, 11, 0x394f86, 3],
  ] as const) {
    const random = seeded(seed * 13);
    const knots = Array.from({ length: 24 }, () => random());
    const count = 96;
    const position: number[] = [];
    const top = (i: number): number => {
      const k = ((i % count) / count) * knots.length;
      const a = knots[Math.floor(k)]!;
      const b = knots[(Math.floor(k) + 1) % knots.length]!;
      const f = k % 1;
      return base + height * (a + (b - a) * f * f * (3 - 2 * f)) + Math.sin(i * 1.9 + seed) * 0.25;
    };
    const point = (i: number, y: number): [number, number, number] => {
      const angle = (i / count) * Math.PI * 2;
      // Lower straight ahead, where things fly in.
      const open = 1 - 0.45 * smooth((Math.cos(angle) - 0.8) / 0.2);
      return [Math.sin(angle) * radius, y * open, -Math.cos(angle) * radius];
    };
    for (let i = 0; i < count; i++) {
      const a = point(i, top(i));
      const b = point(i + 1, top(i + 1));
      const c = point(i, -16);
      const e = point(i + 1, -16);
      position.push(...a, ...c, ...b, ...b, ...c, ...e);
    }
    const geometry = new BufferGeometry();
    geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
    const ridge = painted(geometry, colour, 0);
    // Snow along the top, deep shade below: painted by height, not by normal.
    const p = ridge.getAttribute("position");
    const tone = ridge.getAttribute("color");
    const base_ = [tone.getX(0), tone.getY(0), tone.getZ(0)];
    for (let i = 0; i < p.count; i++) {
      const snow = p.getY(i) > 0 ? 1 : 0.25;
      tone.setXYZ(
        i,
        base_[0]! * 0.2 * snow + 0.004,
        base_[1]! * 0.2 * snow + 0.007,
        base_[2]! * 0.23 * snow + 0.016,
      );
    }
    into.push(ridge);
    // A thin cold rim along the crest is all that draws a hill against the sky.
    const crest: number[] = [];
    for (let i = 0; i < count; i++) {
      const a = point(i, top(i) + 0.02);
      const b = point(i + 1, top(i + 1) + 0.02);
      const c = point(i, top(i) - radius * 0.004);
      const e = point(i + 1, top(i + 1) - radius * 0.004);
      crest.push(...a, ...c, ...b, ...b, ...c, ...e);
    }
    const rim = new BufferGeometry();
    rim.setAttribute("position", new Float32BufferAttribute(crest, 3));
    into.push(painted(rim, 0x141f3a, 1));
  }
}

/** The teammate's drift: packed flat on top, spreading wide into the snow, and a heap leaning on it. */
function drift(): BufferGeometry {
  const profile = [
    [1.25, -0.85],
    [0.82, -0.32],
    [0.57, -0.06],
    [0.47, 0.1],
    [0.4, 0.25],
    [0.33, 0.37],
    [0.21, MOUND.y - 0.012],
    [0, MOUND.y],
  ].map(([r, y]) => new Vector2(r, y));
  const lathe = new LatheGeometry(new SplineCurve(profile).getPoints(22), 56);
  const at = lathe.getAttribute("position");
  for (let i = 0; i < at.count; i++) {
    const x = at.getX(i);
    const y = at.getY(i);
    const z = at.getZ(i);
    // Lumpy at the sides, level where it stands.
    const k = 1 + 0.11 * bumps(x * 7 + y * 4, z * 7 - y * 3);
    at.setXYZ(i, x * k, y + (y < MOUND.y - 0.05 ? 0.03 * bumps(z * 13, x * 13) : 0), z * k);
  }
  const snow = painted(lathe.translate(MOUND.x, 0, MOUND.z), 0x93a4d4);
  // Bright on top, sinking into the blue of the night at its foot.
  const p = snow.getAttribute("position");
  const tone = snow.getAttribute("color");
  for (let i = 0; i < p.count; i++) {
    const up = smooth((p.getY(i) + 0.3) / 0.75);
    tone.setXYZ(
      i,
      tone.getX(i) * (0.45 + 0.55 * up),
      tone.getY(i) * (0.48 + 0.52 * up),
      tone.getZ(i) * (0.58 + 0.42 * up),
    );
  }
  return snow;
}

export function land(): BufferGeometry[] {
  const parts: BufferGeometry[] = [];
  const glows: Vector3[] = [];
  village(parts, glows);
  parts.push(slope(glows));
  hills(parts);
  // Snow ploughed up along both edges of the track.
  for (const side of [-1, 1]) {
    const bank = new CylinderGeometry(1, 1, 69, 20, 90, true)
      .rotateX(-Math.PI / 2)
      .scale(0.2, 0.1, 1);
    heap(bank, 0.2).translate(side * 1.5, -0.05, -35.7);
    parts.push(painted(bank, 0x8696c2));
  }
  parts.push(drift());
  return parts;
}
