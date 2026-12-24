/** The small people and animals, built side on and facing right, one per frame of their movement. */
import { TorusGeometry, Vector3 } from "three";
import { lantern } from "./town-fittings";
import { box, join, lump, place, rod, SNOW, v } from "./town-shapes";
import { createSoup, type Look, type Soup } from "./town-soup";

/** Atlas pixels per metre. */
export const PIXELS = 48;

interface Figure {
  /** Cell size and frames. */
  w: number;
  h: number;
  frames: number;
  build(soup: Soup, x: number, y: number, turn: number): void;
}

const DARK: Look = { color: 0x241c30 };
const SKIN: Look = { color: 0xe8b090 };
const WOOD: Look = { color: 0x6a4228 };

/** A walking or gliding person, feet at (x, y). `turn` is 0 to 1 through one stride. */
function person(soup: Soup, x: number, y: number, turn: number, size: number, coat: number, hat: number, pose: "walk" | "skate" | "carry" | "pull"): void {
  const at = place(x, y, 0, 0, 0, 0, size, size, size);
  const a = turn * Math.PI * 2;
  const glide = pose === "skate";
  const lean = glide ? 0.16 : pose === "pull" ? 0.22 : 0.05;
  const bob = Math.abs(Math.cos(a)) * 0.035;
  const hip = v(0, 0.78 + bob, 0);
  const neck = v(lean * 0.6, 1.36 + bob, 0);
  for (const [side, phase] of [[1, 0], [-1, Math.PI]] as const) {
    const swing = Math.sin(a + phase);
    const lift = Math.max(0, Math.cos(a + phase));
    const foot = glide ? v(swing * 0.34 - 0.04, 0.07 + lift * 0.09, side * 0.1) : v(swing * 0.28, 0.06 + lift * 0.13, side * 0.1);
    const knee = hip.clone().lerp(foot, 0.5).add(v(0.07 + lift * 0.09, 0.02, 0));
    rod(soup, DARK, at, hip, knee, 0.085, 0.07);
    rod(soup, DARK, at, knee, foot, 0.07, 0.055);
    box(soup, { color: 0x3a2418 }, at, 0.2, 0.09, 0.11, foot.x + 0.05, foot.y - 0.02, foot.z);
    if (glide) box(soup, { color: 0xd8e4f8 }, at, 0.3, 0.025, 0.03, foot.x + 0.05, foot.y - 0.08, foot.z);
    const shoulder = v(neck.x - 0.02, neck.y - 0.1, side * 0.2);
    const reach = pose === "carry" ? v(0.3, -0.24, 0) : pose === "pull" ? v(-0.3, -0.42, 0) : v(-swing * (glide ? 0.4 : 0.22), glide ? -0.28 : -0.5, side * 0.06);
    const hand = shoulder.clone().add(reach);
    rod(soup, { color: coat }, at, shoulder, hand, 0.065, 0.05);
    lump(soup, { color: hat }, at, hand.x, hand.y, hand.z, 0.055, 0.055, 0.055, 1, 0);
  }
  rod(soup, { color: coat }, at, v(0, hip.y - 0.06, 0), neck, 0.24, 0.17, 12);
  lump(soup, { color: coat }, at, hip.x, hip.y, 0, 0.23, 0.16, 0.21, 2, 0.04);
  lump(soup, SKIN, at, neck.x + 0.02, neck.y + 0.16, 0, 0.15, 0.16, 0.15, 3, 0);
  lump(soup, { color: hat }, at, neck.x, neck.y + 0.27, 0, 0.165, 0.11, 0.165, 4, 0.03);
  lump(soup, SNOW, at, neck.x - 0.02, neck.y + 0.4, 0, 0.065, 0.065, 0.065, 5, 0.1);
  soup.add(new TorusGeometry(0.13, 0.05, 7, 14), { color: hat }, join(at, place(neck.x, neck.y + 0.01, 0, 0, Math.PI / 2)));
  box(soup, { color: hat }, at, 0.09, 0.3, 0.05, neck.x - 0.19 - Math.sin(a) * 0.03, neck.y - 0.1, 0.1, 0, 0, -0.5 - Math.sin(a) * 0.15);
  if (pose === "carry") for (let i = 0; i < 4; i++) rod(soup, WOOD, at, v(0.34, neck.y - 0.42 + i * 0.09, -0.3), v(0.36 + (i % 2) * 0.05, neck.y - 0.42 + i * 0.09, 0.3), 0.055, 0.055);
}

function dog(soup: Soup, x: number, y: number, turn: number): void {
  const at = place(x, y, 0);
  const coat: Look = { color: 0x8a5a34 };
  const a = turn * Math.PI * 2;
  const bob = Math.max(0, Math.sin(a)) * 0.09;
  lump(soup, coat, at, 0, 0.38 + bob, 0, 0.33, 0.17, 0.15, 1, 0.05);
  lump(soup, coat, at, 0.36, 0.55 + bob, 0, 0.14, 0.13, 0.12, 2, 0.04);
  rod(soup, coat, at, v(0.44, 0.52 + bob, 0), v(0.58, 0.49 + bob, 0), 0.065, 0.04);
  lump(soup, DARK, at, 0.6, 0.5 + bob, 0, 0.03, 0.028, 0.03, 1, 0);
  lump(soup, { color: 0x4a2c18 }, at, 0.31, 0.62 + bob, 0.1, 0.05, 0.1, 0.03, 1, 0);
  rod(soup, coat, at, v(-0.3, 0.44 + bob, 0), v(-0.47, 0.66 + bob + Math.sin(a * 2) * 0.05, 0), 0.05, 0.02);
  for (const [root, phase] of [[0.2, 0], [0.24, 0.5], [-0.2, Math.PI], [-0.24, Math.PI + 0.5]] as const) {
    const swing = Math.sin(a + phase);
    rod(soup, coat, at, v(root, 0.34 + bob, phase > 3 ? -0.08 : 0.08), v(root + swing * 0.2, 0.03 + Math.max(0, Math.cos(a + phase)) * 0.14, 0), 0.05, 0.028);
  }
  box(soup, { color: 0xb3342f }, at, 0.06, 0.06, 0.26, 0.28, 0.47 + bob, 0);
}

function sledge(soup: Soup, x: number, y: number, turn: number): void {
  person(soup, x + 0.65, y, turn, 1, 0x35527c, 0xc23b34, "pull");
  const at = place(x - 0.55, y, 0);
  for (const z of [-0.2, 0.2]) {
    rod(soup, WOOD, at, v(-0.5, 0.05, z), v(0.45, 0.05, z), 0.03, 0.03);
    rod(soup, WOOD, at, v(0.45, 0.05, z), v(0.62, 0.22, z), 0.03, 0.02);
    for (const sx of [-0.35, 0.25]) rod(soup, WOOD, at, v(sx, 0.05, z), v(sx, 0.25, z), 0.025, 0.025);
  }
  box(soup, WOOD, at, 0.9, 0.06, 0.48, -0.03, 0.27, 0);
  rod(soup, DARK, at, v(0.55, 0.22, 0), v(0.95, 0.62, 0), 0.012, 0.012, 4);
  // A small passenger.
  const child = place(x - 0.6, y + 0.26, 0);
  lump(soup, { color: 0x3f6b52 }, child, 0, 0.22, 0, 0.17, 0.22, 0.17, 6, 0.04);
  lump(soup, SKIN, child, 0.02, 0.52, 0, 0.12, 0.12, 0.12, 7, 0);
  lump(soup, { color: 0xd9a13a }, child, 0, 0.62, 0, 0.13, 0.09, 0.13, 8, 0.03);
  rod(soup, DARK, child, v(0.05, 0.08, 0.08), v(0.45, 0.1, 0.1), 0.06, 0.05);
}

function sleigh(soup: Soup, x: number, y: number, turn: number): void {
  const a = turn * Math.PI * 2;
  const horse: Look = { color: 0x6a3a22 };
  const at = place(x + 0.75, y, 0);
  const bob = Math.abs(Math.sin(a)) * 0.04;
  lump(soup, horse, at, 0, 1.05 + bob, 0, 0.62, 0.34, 0.28, 1, 0.05);
  rod(soup, horse, at, v(0.42, 1.14 + bob, 0), v(0.82, 1.65 + bob, 0), 0.2, 0.11);
  lump(soup, horse, at, 0.9, 1.68 + bob, 0, 0.17, 0.14, 0.12, 2, 0.03);
  rod(soup, horse, at, v(0.96, 1.68 + bob, 0), v(1.22, 1.46 + bob, 0), 0.1, 0.065);
  for (const z of [-0.08, 0.08]) rod(soup, horse, at, v(0.84, 1.78 + bob, z), v(0.8, 1.99 + bob, z), 0.045, 0.008);
  for (let i = 0; i < 6; i++) lump(soup, DARK, at, 0.44 + i * 0.075, 1.32 + i * 0.085 + bob, 0, 0.07, 0.1, 0.05, i + 1, 0.3);
  rod(soup, DARK, at, v(-0.58, 1.14 + bob, 0), v(-0.9, 0.62 + bob, 0), 0.1, 0.03);
  for (const [root, phase] of [[0.42, 0], [0.34, Math.PI], [-0.36, Math.PI * 0.5], [-0.46, Math.PI * 1.5]] as const) {
    const swing = Math.sin(a + phase);
    const hoof = v(root + swing * 0.3, 0.08 + Math.max(0, Math.cos(a + phase)) * 0.3, phase < 2 ? 0.14 : -0.14);
    const knee = v(root, 0.9 + bob, hoof.z).lerp(hoof, 0.5).add(v(root > 0 ? 0.1 : -0.1, 0, 0));
    rod(soup, horse, at, v(root, 0.92 + bob, hoof.z), knee, 0.1, 0.055);
    rod(soup, horse, at, knee, hoof, 0.055, 0.045);
    lump(soup, DARK, at, hoof.x, hoof.y - 0.02, hoof.z, 0.07, 0.06, 0.06, 1, 0);
  }
  box(soup, { color: 0xc9973f }, at, 0.08, 0.6, 0.6, 0.36, 1.1 + bob, 0, 0, 0, -0.5);
  // The sleigh behind: red sides, curled runners, a driver and a lantern.
  const car = place(x - 1.05, y, 0);
  const paint: Look = { color: 0xa8302e };
  box(soup, paint, car, 1.15, 0.45, 0.62, 0, 0.62, 0);
  box(soup, paint, car, 0.16, 0.62, 0.62, -0.62, 0.9, 0, 0, 0, 0.2);
  box(soup, paint, car, 0.14, 0.4, 0.62, 0.6, 0.78, 0, 0, 0, -0.35);
  box(soup, { color: 0xd9a13a }, car, 1.2, 0.05, 0.64, 0, 0.86, 0);
  for (const z of [-0.3, 0.3]) {
    rod(soup, DARK, car, v(-0.75, 0.08, z), v(0.7, 0.08, z), 0.035, 0.035);
    rod(soup, DARK, car, v(0.7, 0.08, z), v(0.95, 0.42, z), 0.035, 0.02);
    for (const sx of [-0.4, 0.4]) rod(soup, DARK, car, v(sx, 0.08, z), v(sx, 0.42, z), 0.03, 0.03);
  }
  rod(soup, DARK, car, v(0.62, 0.66, 0.3), v(1.6, 1.0 + bob, 0.28), 0.03, 0.03, 4);
  person(soup, x - 1.15, y + 0.32, 0.25, 0.82, 0x35527c, 0x3f6b52, "carry");
  lump(soup, SNOW, car, -0.35, 1.0, 0, 0.22, 0.14, 0.26, 4);
  rod(soup, DARK, car, v(0.55, 0.9, 0.34), v(0.62, 1.55, 0.34), 0.022, 0.022, 4);
  lantern(soup, car, new Vector3(0.7, 1.55, 0.36), 0.26, 2.2);
}

export const FIGURES: Record<string, Figure> = {
  walker: { w: 1.2, h: 2.0, frames: 8, build: (s, x, y, t) => person(s, x, y, t, 1, 0x8a3a34, 0x3f6b52, "walk") },
  carrier: { w: 1.2, h: 2.0, frames: 8, build: (s, x, y, t) => person(s, x, y, t, 1, 0x3f6b52, 0xd9a13a, "carry") },
  child: { w: 1.2, h: 1.6, frames: 8, build: (s, x, y, t) => person(s, x, y, t, 0.74, 0xc23b34, 0xd9a13a, "skate") },
  friend: { w: 1.2, h: 1.6, frames: 8, build: (s, x, y, t) => person(s, x, y, t, 0.7, 0x35527c, 0xc23b34, "skate") },
  dog: { w: 1.4, h: 1.0, frames: 8, build: dog },
  sledge: { w: 2.6, h: 2.0, frames: 8, build: sledge },
  sleigh: { w: 4.6, h: 2.6, frames: 6, build: sleigh },
};

/** All frames stood in rows on a wall, one row per figure; the atlas is a straight view of it. */
export function buildFigures() {
  const soup = createSoup();
  const cells: Record<string, { rect: [number, number, number, number]; frames: number; metres: number }> = {};
  let top = 0;
  let width = 0;
  for (const [name, figure] of Object.entries(FIGURES)) {
    const w = Math.round(figure.w * PIXELS);
    const h = Math.round(figure.h * PIXELS);
    cells[name] = { rect: [0, top, w, h], frames: figure.frames, metres: figure.h };
    for (let i = 0; i < figure.frames; i++) figure.build(soup, ((i + 0.5) * w) / PIXELS, -(top + h) / PIXELS + 0.05, i / figure.frames);
    top += h;
    width = Math.max(width, w * figure.frames);
  }
  return { soup, cells, width, height: top };
}
