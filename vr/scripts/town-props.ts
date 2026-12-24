/** The small things people left about: fences, a well, the footbridge, a bench and fire, haystack, sheds, snowman. */
import { ConeGeometry, CylinderGeometry, TorusGeometry, Vector3 } from "three";
import { seeded } from "../src/room/geometry";
import { bulb, icicles, lantern, roofSnow, window_ } from "./town-fittings";
import { at as spot, BENCH, BRIDGE, BROOK, CAMPFIRE, HAYSTACK, LANTERNS, SHEDS, SNOWMAN, type Spot, TREE, WELL } from "./town-plan";
import { height, near } from "./town-ground";
import { box, join, lump, panel, place, rod, SNOW, v } from "./town-shapes";
import { fir } from "./town-trees";
import type { Look, Soup } from "./town-soup";

const RAIL: Look = { color: 0x6a4630 };
const POST: Look = { color: 0x54382a };

/** A crooked fence along points of the plan, each post leaning its own way. */
export function fence(soup: Soup, line: Spot[], seed: number): void {
  const random = seeded(seed);
  const at = place(0, 0, 0);
  let last: Vector3 | undefined;
  for (let i = 1; i < line.length; i++) {
    const [ax, az] = line[i - 1]!;
    const [bx, bz] = line[i]!;
    const pieces = Math.max(1, Math.round(Math.hypot(bx - ax, bz - az) / 0.75));
    for (let p = i > 1 ? 1 : 0; p <= pieces; p++) {
      const x = ax + ((bx - ax) * p) / pieces;
      const z = az + ((bz - az) * p) / pieces;
      const foot = v(x, height(x, z) - 0.05, z);
      const top = foot.clone().add(v((random() - 0.5) * 0.18, 0.85 + random() * 0.2, (random() - 0.5) * 0.18));
      rod(soup, POST, at, foot, top, 0.055, 0.048, 6);
      lump(soup, SNOW, at, top.x, top.y + 0.04, top.z, 0.085, 0.065, 0.085, p + 2);
      if (last) {
        for (const h of [0.4, 0.72]) {
          rod(soup, RAIL, at, v(last.x, last.y + h + random() * 0.05, last.z), v(foot.x, foot.y + h + random() * 0.05, foot.z), 0.03, 0.03, 5);
        }
        rod(soup, SNOW, at, v(last.x, last.y + 0.775, last.z), v(foot.x, foot.y + 0.775, foot.z), 0.028, 0.028, 5);
      }
      last = foot;
    }
  }
}

function footbridge(soup: Soup): void {
  const [x, z] = spot(BRIDGE.az, BRIDGE.d);
  // Across the brook: square to its run here.
  const [ax, az] = BROOK[4]!;
  const [bx, bz] = BROOK[5]!;
  const yaw = Math.atan2(bx - ax, bz - az) + Math.PI / 2;
  const bank = height(x + Math.sin(yaw) * 2.1, z + Math.cos(yaw) * 2.1);
  const at = place(x, bank, z, yaw);
  const arch = (w: number): number => Math.cos((w / 4.4) * Math.PI) * 0.42;
  for (let w = -2.1; w <= 2.1; w += 0.26) box(soup, RAIL, at, 1.25, 0.09, 0.24, 0, arch(w), w, 0, Math.sin((w / 4.4) * Math.PI) * 0.3);
  for (const side of [-0.66, 0.66]) {
    for (let w = -2.1; w < 2; w += 0.7) rod(soup, POST, at, v(side, arch(w) - 0.1, w), v(side, arch(w) + 0.75, w), 0.05, 0.045, 6);
    for (let w = -2.1; w < 1.9; w += 0.35) {
      rod(soup, RAIL, at, v(side, arch(w) + 0.72, w), v(side, arch(w + 0.35) + 0.72, w + 0.35), 0.05, 0.05, 6);
      rod(soup, SNOW, at, v(side, arch(w) + 0.775, w), v(side, arch(w + 0.35) + 0.775, w + 0.35), 0.04, 0.04, 5);
    }
  }
  lantern(soup, at, v(0.66, arch(-2.1) + 1.0, -2.1), 0.2, 1.6);
}

function bench(soup: Soup): void {
  const [x, z] = spot(BENCH.az, BENCH.d);
  const at = place(x, height(x, z), z, Math.atan2(-x, -z) + (BENCH.turn * Math.PI) / 180 + Math.PI * 0.15);
  for (const dz of [-0.16, 0, 0.16]) box(soup, RAIL, at, 1.7, 0.06, 0.13, 0, 0.45, dz);
  for (const dy of [0.7, 0.9]) box(soup, RAIL, at, 1.7, 0.13, 0.05, 0, dy, -0.26, 0, -0.15);
  for (const dx of [-0.75, 0.75]) {
    box(soup, POST, at, 0.1, 0.45, 0.4, dx, 0.22, 0);
    box(soup, POST, at, 0.08, 0.6, 0.08, dx, 0.72, -0.25, 0, -0.15);
  }
  lump(soup, SNOW, at, -0.45, 0.51, 0, 0.36, 0.07, 0.19, 4);
  lump(soup, SNOW, at, 0, 0.99, -0.29, 0.8, 0.06, 0.07, 5);
}

function campfire(soup: Soup, fires: Vector3[]): void {
  const [x, z] = spot(CAMPFIRE.az, CAMPFIRE.d);
  const at = place(x, height(x, z), z);
  for (let i = 0; i < 11; i++) lump(soup, { color: 0x5a5260 }, at, Math.cos(i * 0.571) * 0.55, 0.07, Math.sin(i * 0.571) * 0.55, 0.15, 0.1, 0.13, i + 1);
  for (let i = 0; i < 5; i++) {
    const a = i * 1.257;
    rod(soup, { color: 0x2a140c, emit: [0xff6a20, 0.35] }, at, v(Math.cos(a) * 0.45, 0.08, Math.sin(a) * 0.45), v(-Math.cos(a) * 0.05, 0.45, -Math.sin(a) * 0.05), 0.07, 0.05, 7);
  }
  lump(soup, { color: 0x200800, emit: [0xff7a24, 2.2] }, at, 0, 0.14, 0, 0.3, 0.12, 0.3, 8, 0.3);
  const flame = v(x, height(x, z) + 0.3, z);
  fires.push(flame);
  soup.glow(flame.clone().add(v(0, 0.35, 0)), 0xff8a34, 11, 11);
}

/** The one dressed fir of the clearing: a spiral of small lights, glass balls and a star. */
function dressed(soup: Soup): void {
  const [x, z] = spot(TREE.az, TREE.d);
  const y = height(x, z);
  const h = TREE.height;
  fir(soup, x, y, z, h, 4242, 16, 0.75);
  const at = place(x, y - 0.15, z);
  const radius = (k: number): number => h * 0.23 * (1 - k) ** 0.82 + h * 0.04;
  const string = soup.lamp(3, 0.37);
  for (let i = 0; i < 170; i++) {
    const k = 0.1 + (i / 170) * 0.83;
    const a = i * 0.47;
    const r = radius(k) * 0.93;
    bulb(soup, at, v(Math.cos(a) * r, h * k - r * 0.12, Math.sin(a) * r), [0xffc45a, 0xff5648, 0xffc45a, 0x5ac4ff, 0xffe2a0][i % 5]!, string, 0.042);
  }
  const random = seeded(5);
  for (let i = 0; i < 34; i++) {
    const k = 0.14 + random() * 0.7;
    const a = random() * 6.28;
    const r = radius(k) * 0.96;
    lump(soup, { color: [0xc22f34, 0xd9a13a, 0x3a6fc4][i % 3]!, kind: "ice" }, at, Math.cos(a) * r, h * k - r * 0.22, Math.sin(a) * r, 0.11, 0.11, 0.11, 1, 0);
  }
  const star: Array<[number, number, number]> = [];
  for (let i = 0; i < 10; i++) {
    const r = i % 2 ? 0.14 : 0.36;
    star.push([Math.sin((i / 10) * Math.PI * 2) * r, h * 1.03 + Math.cos((i / 10) * Math.PI * 2) * r, 0]);
  }
  panel(soup, { color: 0x302000, emit: [0xffd060, 2.6] }, join(at, place(0, 0, 0, Math.atan2(-x, -z))), star.reverse());
  for (const [k, color] of [[0.3, 0xffb050], [0.62, 0xff6a50], [1.02, 0xffd060]] as const) soup.glow(v(x, y + h * k, z + radius(k) + 0.3), color, 2.2, 7);
}

function well(soup: Soup): void {
  const [x, z] = spot(WELL.az, WELL.d);
  const at = place(x, height(x, z), z, 0.5);
  for (let i = 0; i < 26; i++) {
    const a = (i % 13) * 0.483 + (i > 12 ? 0.24 : 0);
    lump(soup, { color: 0x6a606e }, at, Math.cos(a) * 0.55, i > 12 ? 0.5 : 0.2, Math.sin(a) * 0.55, 0.18, 0.17, 0.18, i + 1);
  }
  soup.add(new TorusGeometry(0.55, 0.08, 6, 24), SNOW, join(at, place(0, 0.68, 0, 0, Math.PI / 2)));
  for (const dx of [-0.62, 0.62]) rod(soup, POST, at, v(dx, 0, 0), v(dx, 1.75, 0), 0.06, 0.05, 7);
  rod(soup, RAIL, at, v(-0.62, 1.35, 0), v(0.62, 1.35, 0), 0.07, 0.07, 8);
  rod(soup, POST, at, v(0.1, 1.35, 0), v(0.1, 0.95, 0), 0.012, 0.012, 4);
  soup.add(new CylinderGeometry(0.15, 0.12, 0.24, 10), RAIL, join(at, place(0.1, 0.85, 0)));
  const hood = join(at, place(0, 0, 0, Math.PI / 2));
  for (const side of [1, -1] as const) {
    box(soup, POST, hood, 1.0, 0.06, 0.9, 0, 1.92, side * 0.38, 0, side * 0.55);
    roofSnow(soup, hood, 1.08, 0.82, 0.5, 2.2, side, 0.2, 40);
  }
}

function haystack(soup: Soup): void {
  const [x, z] = spot(HAYSTACK.az, HAYSTACK.d);
  const at = place(x, height(x, z) - 0.1, z);
  soup.add(new CylinderGeometry(0.85, 1.05, 0.9, 14), { color: 0x8a6a34 }, join(at, place(0, 0.45, 0)));
  soup.add(new ConeGeometry(1.0, 1.25, 14), { color: 0x9a7a3c }, join(at, place(0, 1.5, 0)));
  const random = seeded(12);
  for (let i = 0; i < 260; i++) {
    const a = random() * 6.28;
    const k = random();
    const r = k < 0.5 ? 1.05 - k * 0.4 : 0.95 * (1 - (k - 0.5) * 2);
    const y = k < 0.5 ? k * 1.8 : 0.9 + (k - 0.5) * 2 * 1.2;
    rod(soup, { color: random() < 0.5 ? 0xb8934a : 0x76582a }, at, v(Math.cos(a) * r, y, Math.sin(a) * r), v(Math.cos(a) * (r + 0.1), y - 0.22, Math.sin(a) * (r + 0.1)), 0.014, 0.004, 3);
  }
  lump(soup, SNOW, at, 0, 1.92, 0, 0.56, 0.34, 0.56, 6);
  rod(soup, POST, at, v(0, 1.9, 0), v(0.05, 2.5, 0), 0.035, 0.025, 6);
}

function sheds(soup: Soup): void {
  SHEDS.forEach((shed, n) => {
    const [x, z] = spot(shed.az, shed.d);
    const at = place(x, height(x, z) - 0.05, z, Math.atan2(-x, -z) + (shed.turn * Math.PI) / 180);
    const w = shed.width;
    box(soup, { color: 0x4e3120 }, at, w, 1.8, 1.8, 0, 0.9, 0);
    for (let bx = -w / 2 + 0.12; bx < w / 2; bx += 0.22) box(soup, { color: bx % 0.44 > 0.2 ? 0x5e3c26 : 0x452a1c }, at, 0.19, 1.8, 0.05, bx, 0.9, 0.91);
    box(soup, { color: 0x2c1a12 }, at, 0.8, 1.45, 0.06, -w * 0.18, 0.72, 0.95);
    rod(soup, RAIL, at, v(-w * 0.18 - 0.38, 0.15, 0.99), v(-w * 0.18 + 0.38, 1.35, 0.99), 0.035, 0.035, 5);
    const hood = join(at, place(0, 0, 0));
    for (const side of [1, -1] as const) {
      box(soup, POST, hood, w + 0.5, 0.08, 1.35, 0, 2.08, side * 0.55, 0, side * 0.55);
      roofSnow(soup, hood, w + 0.6, 1.2, 0.73, 2.48, side, 0.26, 50 + n);
    }
    for (const end of [-1, 1]) panel(soup, { color: 0x4e3120 }, join(at, place((end * w) / 2, 0, 0, (end * Math.PI) / 2)), [[-0.9, 1.78, 0], [0.9, 1.78, 0], [0, 2.4, 0]]);
    icicles(soup, at, -w / 2 - 0.2, w / 2 + 0.2, 1.68, 1.18, 60 + n);
    window_(soup, join(at, place(0, 0, 0.78)), w * 0.26, 1.15, 0.4, 0.4, { trim: 0x9a7a54, seed: 70 + n });
    lantern(soup, at, v(w * 0.04, 1.62, 1.18), 0.18, 1.6);
  });
}

function snowman(soup: Soup): void {
  const [x, z] = spot(SNOWMAN.az, SNOWMAN.d);
  const at = place(x, height(x, z) - 0.05, z, Math.atan2(-x, -z) - 0.25);
  lump(soup, SNOW, at, 0, 0.4, 0, 0.48, 0.44, 0.48, 1, 0.05);
  lump(soup, SNOW, at, 0, 1.02, 0, 0.33, 0.31, 0.33, 2, 0.05);
  lump(soup, SNOW, at, 0, 1.47, 0, 0.23, 0.22, 0.23, 3, 0.05);
  for (const dx of [-0.075, 0.075]) lump(soup, { color: 0x14101a }, at, dx, 1.53, 0.21, 0.028, 0.028, 0.02, 1, 0);
  rod(soup, { color: 0xe0782a }, at, v(0, 1.46, 0.2), v(0.03, 1.43, 0.46), 0.04, 0.004, 7);
  for (const dy of [0.92, 1.05, 1.17]) lump(soup, { color: 0x14101a }, at, 0, dy, 0.33 - Math.abs(dy - 1.02) * 0.4, 0.03, 0.03, 0.02, 1, 0);
  soup.add(new TorusGeometry(0.22, 0.065, 7, 18), { color: 0xb3342f }, join(at, place(0, 1.27, 0, 0, Math.PI / 2)));
  box(soup, { color: 0xb3342f }, at, 0.11, 0.36, 0.05, 0.14, 1.1, 0.26, 0, -0.2, 0.15);
  soup.add(new CylinderGeometry(0.15, 0.16, 0.24, 12), { color: 0x241c34 }, join(at, place(0, 1.76, 0, 0, 0, -0.12)));
  soup.add(new CylinderGeometry(0.25, 0.25, 0.04, 14), { color: 0x241c34 }, join(at, place(0, 1.66, 0, 0, 0, -0.12)));
  for (const side of [-1, 1]) {
    const hand = v(side * 0.82, 1.3, 0.05);
    rod(soup, { color: 0x3a2418 }, at, v(side * 0.28, 1.08, 0), hand, 0.025, 0.018, 5);
    rod(soup, { color: 0x3a2418 }, at, hand, v(side * 0.95, 1.48, 0.08), 0.015, 0.008, 4);
  }
}

export function buildProps(soup: Soup, layerAt: (d: number) => number, fires: Vector3[]): void {
  const at = place(0, 0, 0);
  const here = <T>(d: number, make: () => T): T => ((soup.layer = layerAt(d)), make());
  here(BRIDGE.d, () => footbridge(soup));
  here(BENCH.d, () => bench(soup));
  here(CAMPFIRE.d, () => campfire(soup, fires));
  here(TREE.d, () => dressed(soup));
  here(WELL.d, () => well(soup));
  here(HAYSTACK.d, () => haystack(soup));
  here(SHEDS[0]!.d, () => sheds(soup));
  here(SNOWMAN.d, () => snowman(soup));
  for (const [x, z] of LANTERNS) {
    here(Math.hypot(x, z), () => {
      const y = height(x, z);
      const lean = (near([[x, z], [x + 1, z]], x, z)[1] + x) % 1;
      rod(soup, POST, at, v(x, y - 0.1, z), v(x + lean * 0.06, y + 1.95, z), 0.055, 0.04, 7);
      rod(soup, POST, at, v(x, y + 1.85, z), v(x + 0.38, y + 1.95, z), 0.03, 0.03, 5);
      lantern(soup, at, v(x + 0.38, y + 1.72, z), 0.24, 3.4);
      lump(soup, SNOW, at, x, y + 2.0, z, 0.09, 0.07, 0.09, 3);
    });
  }
}
