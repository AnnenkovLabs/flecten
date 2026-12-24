/** One cottage from its description: walls of logs, planks or timber frame, a deep roof, a porch, firewood. */
import { CylinderGeometry, Matrix4, TorusGeometry, Vector3 } from "three";
import { seeded } from "../src/room/geometry";
import { bulb, icicles, lantern, roofSnow, window_ } from "./town-fittings";
import { at as spot, type CottageSpec } from "./town-plan";
import { box, join, lump, panel, place, rod, SNOW, v } from "./town-shapes";
import type { Look, Soup } from "./town-soup";

const STONE: Look = { color: 0x55505f };
const BEAM: Look = { color: 0x3a2118 };
const LOGS = [0x6b3f24, 0x5c3420, 0x74482a, 0x633a22];
const END: Look = { color: 0xb98a58 };

/** Walls between two points of the plan, seen from outside, `n` pointing out. */
function walls(soup: Soup, at: Matrix4, spec: CottageSpec, width: number, offset: number, turn: number, lift: number, random: () => number): void {
  const face = join(at, join(place(0, 0, 0, turn), place(0, 0, offset)));
  const tone = LOGS[spec.seed % LOGS.length]!;
  if (spec.timber === "log") {
    for (let y = 0.34 + lift; y < spec.wall; y += 0.245) {
      const look = { color: tone + (random() < 0.3 ? 0x0c0704 : 0) };
      rod(soup, look, face, v(-width / 2 - 0.24, y, 0), v(width / 2 + 0.24, y, 0), 0.135, 0.135, 9);
      for (const end of [-1, 1]) {
        const x = end * (width / 2 + 0.245);
        rod(soup, END, face, v(x, y, 0), v(x + end * 0.012, y, 0), 0.11, 0.11, 9);
      }
    }
    return;
  }
  const plank = spec.timber === "plank";
  box(soup, { color: plank ? tone : 0xcbb596 }, face, width, spec.wall, 0.16, 0, spec.wall / 2, 0);
  if (plank) {
    for (let x = -width / 2 + 0.14; x < width / 2; x += 0.28) box(soup, BEAM, face, 0.04, spec.wall - 0.34, 0.03, x, spec.wall / 2 + 0.17, 0.095);
    for (const x of [-width / 2, width / 2]) box(soup, END, face, 0.14, spec.wall, 0.2, x, spec.wall / 2, 0.02);
    return;
  }
  for (const y of [0.42, spec.wall * 0.62, spec.wall - 0.07]) box(soup, BEAM, face, width + 0.1, 0.14, 0.06, 0, y, 0.09);
  const posts = Math.max(2, Math.round(width / 1.35));
  for (let i = 0; i <= posts; i++) box(soup, BEAM, face, 0.13, spec.wall, 0.07, -width / 2 + (i * width) / posts, spec.wall / 2, 0.092);
  for (const end of [-1, 1]) rod(soup, BEAM, face, v(end * (width / 2 - 0.08), 0.45, 0.1), v(end * (width / 2 - width / posts + 0.08), spec.wall * 0.6, 0.1), 0.055, 0.055, 5);
}

function firewood(soup: Soup, at: Matrix4, width: number, random: () => number): void {
  for (let row = 0; row < 5; row++) {
    for (let x = -width / 2 + (row % 2) * 0.07; x < width / 2 - row * 0.05; x += 0.16) {
      const radius = 0.062 + random() * 0.022;
      const y = 0.12 + row * 0.135;
      const out = 0.34 + random() * 0.08;
      rod(soup, { color: 0x4a2e1e }, at, v(x, y, 0.02), v(x, y, out), radius, radius, 7);
      rod(soup, END, at, v(x, y, out), v(x, y, out + 0.008), radius * 0.86, radius * 0.86, 7);
    }
  }
  lump(soup, SNOW, at, 0, 0.82, 0.22, width * 0.46, 0.11, 0.3, 9);
}

export function cottage(soup: Soup, spec: CottageSpec, ground: (x: number, z: number) => number, chimneys: Vector3[]): Matrix4 {
  const random = seeded(spec.seed);
  const [x, z] = spot(spec.az, spec.d);
  const { width: L, depth: D, wall: H } = spec;
  const toEye = Math.atan2(-x, -z);
  const yaw = toEye + (spec.turn * Math.PI) / 180 - (spec.gable ? Math.PI / 2 : 0);
  const base = Math.min(ground(x, z), ground(x + 2, z), ground(x - 2, z), ground(x, z + 2)) + 0.05;
  const at = place(x, base, z, yaw);
  const rise = Math.tan((spec.pitch * Math.PI) / 180) * (D / 2);
  const ridge = H + rise + 0.1;

  box(soup, STONE, at, L + 0.2, 0.7, D + 0.2, 0, 0.02, 0);
  // Behind the logs a dark core, so nothing shows through the gaps.
  box(soup, { color: 0x2a170e }, at, L - 0.1, H, D - 0.1, 0, H / 2, 0);
  walls(soup, at, spec, L, D / 2, 0, 0, random);
  walls(soup, at, spec, L, D / 2, Math.PI, 0, random);
  walls(soup, at, spec, D, L / 2, Math.PI / 2, 0.12, random);
  walls(soup, at, spec, D, L / 2, -Math.PI / 2, 0.12, random);

  // Gables in vertical boards, with a carved barge board along each slope.
  const over = 0.55;
  const overX = 0.45;
  const run = D / 2 + over;
  const drop = (rise * run) / (D / 2);
  for (const end of [-1, 1]) {
    const face = join(at, place((end * L) / 2, 0, 0, (end * Math.PI) / 2));
    panel(soup, { color: 0x5a3724 }, face, [[-D / 2, H - 0.02, 0.06], [D / 2, H - 0.02, 0.06], [0, H + rise, 0.06]]);
    for (let bx = -D / 2 + 0.2; bx < D / 2; bx += 0.24) box(soup, BEAM, face, 0.035, rise * (1 - Math.abs(bx) / (D / 2)), 0.02, bx, H + (rise * (1 - Math.abs(bx) / (D / 2))) / 2, 0.075);
    box(soup, BEAM, face, D + 0.3, 0.13, 0.1, 0, H, 0.1);
    for (const side of [-1, 1]) {
      const top = v(0, ridge, overX - 0.02);
      const low = v(side * run, ridge - drop, overX - 0.02);
      rod(soup, { color: 0x8a5a34 }, face, top, low, 0.07, 0.07, 5);
      for (let k = 0.06; k < 0.98; k += 0.075) {
        const p = top.clone().lerp(low, k);
        panel(soup, { color: 0x8a5a34 }, face, [[p.x - 0.07, p.y - 0.05, p.z], [p.x, p.y - 0.24, p.z], [p.x + 0.07, p.y - 0.05, p.z]]);
      }
    }
    if (rise > 1.7) window_(soup, face, 0, H + rise * 0.34, 0.5, 0.55, { trim: 0xd8c4a0, seed: spec.seed * 7 + end + 2 });
  }

  // The roof: boards underneath, deep snow on top, icicles along the eaves.
  const pitch = Math.atan2(rise, D / 2);
  for (const side of [1, -1] as const) {
    const slant = Math.hypot(run, drop);
    box(soup, BEAM, at, L + overX * 2 - 0.1, 0.12, slant, 0, ridge - drop / 2 - 0.02, (side * run) / 2, 0, side * pitch);
    roofSnow(soup, at, L + overX * 2 + 0.1, run + 0.05, (drop * (run + 0.05)) / run, ridge + 0.04, side, 0.34, spec.seed + side);
  }
  lump(soup, SNOW, at, 0, ridge + 0.3, 0, L / 2 + overX - 0.12, 0.16, 0.22, spec.seed, 0.06);
  icicles(soup, at, -L / 2 - overX + 0.1, L / 2 + overX - 0.1, ridge - drop - 0.05, run - 0.02, spec.seed + 5);

  // A stone chimney with its cap of snow.
  const cx = L * (random() < 0.5 ? -0.24 : 0.24);
  const cz = -D * 0.14;
  const top = ridge + 0.75;
  box(soup, { color: 0x6a5058 }, at, 0.56, top - H, 0.5, cx, (top + H) / 2, cz);
  for (let y = H + 0.2; y < top; y += 0.19) box(soup, STONE, at, 0.6, 0.035, 0.54, cx, y, cz);
  box(soup, STONE, at, 0.72, 0.14, 0.66, cx, top, cz);
  lump(soup, SNOW, at, cx, top + 0.14, cz, 0.38, 0.14, 0.34, spec.seed + 2);
  chimneys.push(v(cx, top + 0.3, cz).applyMatrix4(at));

  // The side that looks at the window, and the two beside it.
  const front = spec.gable ? join(at, place(L / 2, 0, 0, Math.PI / 2)) : join(at, place(0, 0, D / 2));
  const wide = spec.gable ? D : L;
  const doorX = spec.porch ? -wide * 0.24 : 99;
  const style = (seed: number) => ({ trim: spec.seed % 2 ? 0xe6d6b4 : 0xc9e0dc, shutters: spec.shutters, seed });
  const windows = spec.porch ? [wide * 0.16, ...(wide > 5 ? [wide * 0.39] : [])] : wide > 5 ? [-wide * 0.3, 0.05, wide * 0.3] : [-wide * 0.22, wide * 0.22];
  windows.forEach((wx, i) => window_(soup, front, spec.porch && wide <= 5 ? wide * 0.2 : wx, H * 0.56, windows.length > 2 ? 0.66 : 0.74, 0.86, { ...style(spec.seed * 13 + i), shutters: windows.length > 2 ? undefined : spec.shutters }));
  const sides = spec.gable ? [join(at, place(0, 0, D / 2)), join(at, place(0, 0, -D / 2, Math.PI))] : [join(at, place(L / 2, 0, 0, Math.PI / 2)), join(at, place(-L / 2, 0, 0, -Math.PI / 2))];
  window_(soup, sides[0]!, spec.gable ? L * 0.18 : 0.2, H * 0.55, 0.66, 0.8, style(spec.seed * 17));
  window_(soup, sides[1]!, spec.gable ? -L * 0.24 : 0, H * 0.55, 0.6, 0.76, style(spec.seed * 19));
  firewood(soup, join(sides[1]!, place(spec.gable ? L * 0.22 : 0, 0, 0.1)), 1.5, random);

  if (spec.porch) {
    const porch = join(front, place(doorX, 0, 0));
    box(soup, { color: 0x5a3322 }, porch, 0.98, 1.95, 0.1, 0, 1.22, 0.16);
    for (const px of [-0.3, 0, 0.3]) box(soup, BEAM, porch, 0.03, 1.9, 0.02, px, 1.22, 0.215);
    for (const px of [-0.56, 0.56]) box(soup, { color: 0xd8c4a0 }, porch, 0.12, 2.08, 0.16, px, 1.26, 0.18);
    soup.add(new TorusGeometry(0.22, 0.07, 7, 18), { color: 0x2f6b42 }, join(porch, place(0, 1.66, 0.25)));
    lump(soup, { color: 0xc23b34 }, porch, 0, 1.45, 0.3, 0.09, 0.05, 0.04, 2, 0);
    box(soup, { color: 0x6a4630 }, porch, 1.9, 0.18, 1.2, 0, 0.22, 0.7);
    box(soup, { color: 0x6a4630 }, porch, 1.1, 0.14, 0.34, 0, 0.08, 1.44);
    lump(soup, SNOW, porch, 0.66, 0.34, 1.15, 0.3, 0.08, 0.16, 3);
    for (const px of [-0.82, 0.82]) rod(soup, { color: 0x7a4c2e }, porch, v(px, 0.25, 1.18), v(px, 2.35, 1.18), 0.07, 0.07, 7);
    const hood = join(porch, place(0, 0, 0.75, Math.PI / 2));
    for (const side of [1, -1] as const) {
      box(soup, BEAM, hood, 1.35, 0.08, 1.12, 0, 2.55, side * 0.47, 0, side * 0.55);
      roofSnow(soup, hood, 1.45, 1.02, 0.63, 2.9, side, 0.2, spec.seed + 9);
    }
    panel(soup, { color: 0x6b4228 }, join(porch, place(0, 0, 1.34)), [[-0.85, 2.32, 0], [0.85, 2.32, 0], [0, 2.82, 0]]);
    icicles(soup, porch, -0.9, 0.9, 2.3, 1.36, spec.seed + 11);
    lantern(soup, porch, v(0.82, 1.75, 0.55), 0.24, 3);
    // A string of small lights along the porch roof.
    const string = soup.lamp(3, random());
    for (let i = 0; i <= 14; i++) bulb(soup, porch, v(-0.9 + (i * 1.8) / 14, 2.27 - Math.sin((i / 14) * Math.PI * 3) ** 2 * 0.07, 1.4), [0xff5a48, 0xffc34a, 0x56c8ff, 0x7dff8a][i % 4]!, string, 0.035);
  }

  if (spec.dormer) {
    const y = ridge - drop * 0.42;
    const zz = run * 0.42;
    const small = join(at, place(wide > 5.4 ? -L * 0.12 : 0, y, zz + 0.2));
    box(soup, { color: 0x6b4228 }, small, 1.0, 0.9, 1.0, 0, 0.18, -0.3);
    window_(soup, join(small, place(0, 0, 0.2)), 0, 0.2, 0.5, 0.52, { trim: 0xd8c4a0, seed: spec.seed * 23 });
    const hood = join(small, place(0, 0, -0.2, Math.PI / 2));
    for (const side of [1, -1] as const) roofSnow(soup, hood, 1.35, 0.72, 0.52, 1.18, side, 0.18, spec.seed + 13);
    panel(soup, { color: 0x6b4228 }, join(small, place(0, 0, 0.21)), [[-0.5, 0.62, 0], [0.5, 0.62, 0], [0, 1.02, 0]]);
  }
  // Snow banked against the walls, so the house sits in it.
  for (const [bx, bz] of [[-L / 2, D / 2], [L / 2, D / 2], [-L / 2, -D / 2], [L / 2, -D / 2]] as const) lump(soup, SNOW, at, bx * 1.04, 0.1, bz * 1.06, 0.8, 0.3, 0.7, spec.seed + 31);
  return front;
}
