/** Firs with drooping boughs heavy with snow, and white birches. */
import { BufferGeometry, Float32BufferAttribute, type Matrix4, type Vector3 } from "three";
import { seeded } from "../src/room/geometry";
import { lump, place, rod, SNOW, v } from "./town-shapes";
import type { Look, Soup } from "./town-soup";

function shape(soup: Soup, look: Look, at: Matrix4, triangles: number[]): void {
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(triangles, 3));
  geometry.computeVertexNormals();
  soup.add(geometry, look, at);
}

/** One fir standing on (x, y, z). `detail` is how many boughs a whorl gets. */
export function fir(soup: Soup, x: number, y: number, z: number, height: number, seed: number, detail = 11, snowy = 1): void {
  const random = seeded(seed);
  const at = place(x, y - 0.15, z, random() * 6);
  const tiers = Math.max(5, Math.round(detail * 0.7 + height * 0.6));
  const wide = height * (0.2 + random() * 0.06);
  const green = [0x1f443c, 0x285044, 0x1a3c40, 0x2c5440][Math.floor(random() * 4)]!;
  rod(soup, { color: 0x33201a }, at, v(0, 0, 0), v(0, height * 0.55, 0), height * 0.028, height * 0.012, 6);
  for (let i = 0; i < tiers; i++) {
    const k = i / tiers;
    const level = height * (0.12 + 0.83 * k);
    const reach = wide * (1 - k) ** 0.82 + height * 0.035;
    const drop = reach * (0.34 + random() * 0.14);
    const dark: number[] = [];
    const white: number[] = [];
    for (let b = 0; b < detail; b++) {
      const angle = ((b + random() * 0.6 + (i % 2) * 0.5) / detail) * Math.PI * 2;
      const r = reach * (0.82 + random() * 0.36);
      const half = (Math.PI / detail) * 1.35;
      const rise = height * 0.55 * (0.83 / tiers);
      const point = (a: number, radius: number, h: number): [number, number, number] => [Math.cos(a) * radius, h, Math.sin(a) * radius];
      const root = point(angle, 0, level + rise * 1.5);
      const left = point(angle - half, r * 0.62, level - drop * 0.42);
      const right = point(angle + half, r * 0.62, level - drop * 0.42);
      const middle = point(angle, r * 0.66, level - drop * 0.3 + rise * 0.3);
      const tip = point(angle, r, level - drop + rise * 0.25);
      dark.push(...root, ...middle, ...left, ...root, ...right, ...middle, ...left, ...middle, ...tip, ...middle, ...right, ...tip);
      // Snow lies along the bough, short of its edges, thicker near the middle.
      const load = snowy * (0.36 + random() * 0.46);
      if (load < 0.3) continue;
      const lift = rise * 0.5;
      const up = (p: [number, number, number], in_: number): [number, number, number] => [p[0] * in_, p[1] + lift * load, p[2] * in_];
      const a = up(root, 1);
      const l = up(left, 0.55 + load * 0.3);
      const m = up(middle, 1);
      const rr = up(right, 0.55 + load * 0.3);
      const t = up(tip, 0.74 + load * 0.2);
      white.push(...a, ...m, ...l, ...a, ...rr, ...m, ...l, ...m, ...t, ...m, ...rr, ...t);
    }
    shape(soup, { color: green }, at, dark);
    shape(soup, SNOW, at, white);
  }
  lump(soup, SNOW, at, 0, height * 0.97, 0, height * 0.02, height * 0.055, height * 0.02, seed, 0.1);
}

/** A birch: white trunk with dark marks, thin limbs that fork twice, pillows of snow in the forks. */
export function birch(soup: Soup, x: number, y: number, z: number, height: number, seed: number): void {
  const random = seeded(seed);
  const at = place(x, y - 0.2, z, random() * 6);
  const bark: Look = { color: 0xb9b4c4 };
  const mark: Look = { color: 0x2a242e };
  let from = v(0, 0, 0);
  const lean = (random() - 0.5) * 0.5;
  const limb = (start: Vector3, direction: Vector3, length: number, radius: number, depth: number): void => {
    const end = start.clone().addScaledVector(direction, length);
    rod(soup, depth > 1 ? bark : { color: 0x55465a }, at, start, end, radius, radius * 0.62, depth > 1 ? 6 : 4);
    if (depth > 0 && random() < 0.55) lump(soup, SNOW, at, end.x, end.y + radius, end.z, radius * 3.2, radius * 2, radius * 3.2, seed + depth);
    if (depth === 0) return;
    for (let i = 0; i < 3; i++) {
      const next = direction.clone().multiplyScalar(0.8).add(v(random() - 0.5, random() * 0.7 - 0.2, random() - 0.5)).normalize();
      limb(start.clone().lerp(end, 0.45 + i * 0.27), next, length * (0.55 + random() * 0.2), radius * 0.45, depth - 1);
    }
  };
  const trunk = height * 0.62;
  for (let i = 0; i < 9; i++) {
    const to = v(lean * ((i + 1) / 9) ** 2, (trunk * (i + 1)) / 9, 0);
    const radius = height * 0.022 * (1 - i * 0.065);
    rod(soup, bark, at, from, to, radius, radius * 0.93, 8);
    if (random() < 0.8) {
      const t = random();
      rod(soup, mark, at, from.clone().lerp(to, t), from.clone().lerp(to, Math.min(1, t + 0.09)), radius * 1.04, radius * 1.02, 8);
    }
    if (i > 3) limb(to, v((random() - 0.5) * 1.6, 0.75, (random() - 0.5) * 1.6).normalize(), height * 0.2, radius * 0.5, 2);
    from = to;
  }
  limb(from, v(lean * 0.3, 1, 0).normalize(), height * 0.24, height * 0.012, 2);
}
