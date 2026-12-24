/** What makes a cottage a portrait: carved windows, lanterns, deep snow on roofs, icicles. */
import { ConeGeometry, type Matrix4, SphereGeometry, type Vector3 } from "three";
import { seeded } from "../src/room/geometry";
import { noise } from "./town-noise";
import { box, join, lump, panel, place, rod, sheet, SNOW, v } from "./town-shapes";
import type { Look, Soup } from "./town-soup";

export interface WindowStyle {
  trim: number;
  shutters?: number | undefined;
  arched?: boolean;
  seed: number;
}

const WOOD: Look = { color: 0x4a2c1e };

/** A small paned window in a carved frame, on a face whose matrix has x to the right and z out of the wall. */
export function window_(soup: Soup, face: Matrix4, x: number, y: number, w: number, h: number, style: WindowStyle): void {
  const random = seeded(style.seed);
  const at = join(face, place(x, y, 0.16));
  const trim: Look = { color: style.trim };
  // Every window is painted lit; which ones sleep is decided while the village is shown.
  const light = soup.lamp(1, random());
  const warm = [0xffb35a, 0xffa345, 0xffc476, 0xff9a3c][Math.floor(random() * 4)]!;
  // Brighter in the middle and low down, where the lamp in the room stands.
  for (let i = 0; i < 5; i++) {
    for (let j = 0; j < 4; j++) {
      const glow = 1.25 - Math.hypot((i - 2) / 3.4, (j - 1.2) / 3.2) * 0.75 + (random() - 0.5) * 0.1;
      box(soup, { color: 0x241006, emit: [warm, glow], light }, at, w / 5, h / 4, 0.02, -w / 2 + ((i + 0.5) * w) / 5, -h / 2 + ((j + 0.5) * h) / 4, 0);
    }
  }
  const curtain: Look = { color: 0x1c0a08, emit: [0xb0442a, 0.45], light };
  for (const side of [-1, 1]) {
    panel(soup, curtain, at, side < 0 ? [[-w / 2, -h * 0.1, 0.014], [-w * 0.16, h / 2, 0.014], [-w / 2, h / 2, 0.014]] : [[w / 2, -h * 0.1, 0.014], [w / 2, h / 2, 0.014], [w * 0.16, h / 2, 0.014]]);
  }
  const inside = random();
  const shade: Look = { color: 0x1a0c08, emit: [0x5a2410, 0.3], light };
  if (inside < 0.28) {
    // A little fir on the sill inside.
    for (let k = 0; k < 3; k++) panel(soup, shade, at, [[w * 0.06, -h / 2 + k * h * 0.11, 0.016], [w * 0.36, -h / 2 + k * h * 0.11, 0.016], [w * 0.21, -h / 2 + k * h * 0.11 + h * 0.2, 0.016]]);
  } else if (inside < 0.48) {
    // A candle.
    box(soup, shade, at, w * 0.05, h * 0.24, 0.004, -w * 0.22, -h * 0.38, 0.016);
    lump(soup, { color: 0x000000, emit: [0xffe6a8, 2.2], light }, at, -w * 0.22, -h * 0.2, 0.02, w * 0.035, h * 0.06, 0.01, 1, 0);
  }
  soup.glow(v(x, y - h * 0.1, 0.6).applyMatrix4(face), warm, 1.5 * w * h + 0.25, 7, v(0, 0, 1).transformDirection(face));
  // Mullions and the frame around them.
  box(soup, WOOD, at, 0.05, h, 0.04, 0, 0, 0.03);
  box(soup, WOOD, at, w, 0.045, 0.04, 0, h * 0.08, 0.03);
  for (const side of [-1, 1]) {
    box(soup, trim, at, 0.09, h + 0.18, 0.1, side * (w / 2 + 0.045), 0, 0.03);
    if (style.shutters !== undefined) {
      const sx = side * (w / 2 + 0.11 + w * 0.24);
      box(soup, { color: style.shutters }, at, w * 0.48, h + 0.06, 0.05, sx, 0, 0.0);
      for (const dy of [-h * 0.34, h * 0.34]) box(soup, WOOD, at, w * 0.48, 0.05, 0.02, sx, dy, 0.035);
      box(soup, { color: 0x1a0f0c }, at, w * 0.13, w * 0.13, 0.02, sx, h * 0.08, 0.028, 0, 0, Math.PI / 4);
    }
  }
  if (style.arched) {
    const points: Array<[number, number, number]> = [];
    for (let i = 0; i <= 12; i++) points.push([Math.cos((i / 12) * Math.PI) * (w / 2), h / 2 + Math.sin((i / 12) * Math.PI) * (w / 2), 0.02]);
    panel(soup, { color: 0x241006, emit: [0xffb35a, 1], light }, at, points);
    for (let i = 0; i < 12; i++) rod(soup, trim, at, v(points[i]![0] * 1.12, h / 2 + (points[i]![1] - h / 2) * 1.12, 0.04), v(points[i + 1]![0] * 1.12, h / 2 + (points[i + 1]![1] - h / 2) * 1.12, 0.04), 0.05);
  } else {
    box(soup, trim, at, w + 0.26, 0.1, 0.12, 0, h / 2 + 0.07, 0.04);
    // The carved crown over the window.
    panel(soup, trim, at, [[-w / 2 - 0.1, h / 2 + 0.12, 0.09], [w / 2 + 0.1, h / 2 + 0.12, 0.09], [0, h / 2 + 0.34, 0.09]]);
    lump(soup, { color: 0x8a2f2a }, at, 0, h / 2 + 0.19, 0.1, 0.045, 0.045, 0.02, 1, 0);
    lump(soup, SNOW, at, 0, h / 2 + 0.34, 0.06, w * 0.24, 0.05, 0.07, style.seed);
  }
  box(soup, trim, at, w + 0.3, 0.08, 0.2, 0, -h / 2 - 0.06, 0.06);
  lump(soup, SNOW, at, 0, -h / 2 - 0.01, 0.12, w * 0.6, 0.07, 0.1, style.seed + 3);
  // The apron below the sill.
  for (let i = -2; i <= 2; i++) panel(soup, trim, at, [[i * w * 0.2 - w * 0.09, -h / 2 - 0.1, 0.08], [i * w * 0.2, -h / 2 - 0.22, 0.08], [i * w * 0.2 + w * 0.09, -h / 2 - 0.1, 0.08]]);
}

/** A small lantern: glass, frame and cap; `position` is the middle of the glass, in the space of `at`. */
export function lantern(soup: Soup, at: Matrix4, position: Vector3, size = 0.22, power = 2.2): void {
  const light = soup.lamp(2, (position.x * 7.3 + position.z * 3.1) % 1);
  const iron: Look = { color: 0x1a1418 };
  const here = join(at, place(position.x, position.y, position.z));
  box(soup, { color: 0x201000, emit: [0xffc067, 2.4], light }, here, size * 0.7, size, size * 0.7, 0, 0, 0);
  for (const sx of [-1, 1]) for (const sz of [-1, 1]) box(soup, iron, here, size * 0.09, size * 1.1, size * 0.09, sx * size * 0.37, 0, sz * size * 0.37);
  soup.add(new ConeGeometry(size * 0.72, size * 0.45, 4), iron, join(here, place(0, size * 0.75, 0, Math.PI / 4)));
  lump(soup, SNOW, here, 0, size * 0.95, 0, size * 0.34, size * 0.16, size * 0.34, 5);
  soup.glow(v(0, 0, 0).applyMatrix4(here), 0xffb257, power, 9);
}

/**
 * Deep snow on one roof slope. The slope runs from the ridge (w 0) to the eave (w 1) toward +z or -z,
 * with soft edges that round off and sag a little over the eave.
 */
export function roofSnow(soup: Soup, at: Matrix4, length: number, run: number, rise: number, ridgeY: number, side: 1 | -1, depth: number, seed: number): void {
  const slant = Math.hypot(run, rise);
  const ny = run / slant;
  const nz = rise / slant;
  const round = (from: number): number => Math.sqrt(Math.max(0, 1 - (1 - Math.min(1, from / (depth * 1.1))) ** 2));
  sheet(soup, SNOW, at, Math.ceil(length / 0.16), Math.ceil(slant / 0.14), (u, w, out) => {
    // Mirrored slopes run the other way round, so their faces still point out.
    const x = ((side > 0 ? u : 1 - u) - 0.5) * length;
    const wavy = 1 + (noise(x * 1.6 + seed, w * 3) - 0.5) * 0.5;
    const edge = round(Math.min(x + length / 2, length / 2 - x));
    const lip = round((1 - w) * slant);
    const drift = depth * wavy * edge * (0.3 + 0.7 * lip) * (1 + 0.12 * (1 - w));
    const droop = Math.max(0, w - 0.9) * 10;
    const along = w * slant + (noise(x * 3.1 + seed, 7) - 0.3) * 0.16 * droop;
    out.set(x, ridgeY - (rise * along) / slant + drift * ny - droop * droop * 0.05, side * ((run * along) / slant + drift * nz * (w > 0.02 ? 1 : 0)));
  });
}

export function icicles(soup: Soup, at: Matrix4, from: number, to: number, y: number, z: number, seed: number): void {
  const random = seeded(seed);
  for (let x = from; x < to; x += 0.09 + random() * 0.22) {
    const length = 0.07 + random() ** 3 * 0.42;
    soup.add(new ConeGeometry(0.022 + random() * 0.012, length, 5), { color: 0xbcd4f4, emit: [0x6f8fc8, 0.12] }, join(at, place(x, y - length / 2, z, 0, Math.PI)));
  }
}

/** A tiny coloured bulb; all bulbs of one string share a lamp id. */
export function bulb(soup: Soup, at: Matrix4, position: Vector3, color: number, light: number, size = 0.045): void {
  const geometry = new SphereGeometry(size, 6, 4);
  soup.add(geometry, { color: 0x101010, emit: [color, 3], light }, join(at, place(position.x, position.y, position.z)));
}
