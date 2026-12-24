/** The small wooden chapel: steep roof, arched windows, a tower with the clock and a thin spire. */
import { ConeGeometry, CylinderGeometry, TorusGeometry } from "three";
import { angles, type Point } from "../src/room/outside/projection";
import { icicles, lantern, roofSnow, window_ } from "./town-fittings";
import { height } from "./town-ground";
import { at as spot, CHAPEL } from "./town-plan";
import { box, join, lump, panel, place, rod, SNOW, v } from "./town-shapes";
import type { Look, Soup } from "./town-soup";

const WALL: Look = { color: 0x7a5034 };
const BOARD: Look = { color: 0x5a3724 };
const TRIM: Look = { color: 0xd8c4a0 };

/** Returns the clock face's middle and radius, and where fireworks may rise behind it. */
export function chapel(soup: Soup): { clock: Point; radius: number; burst: Point } {
  const [x, z] = spot(CHAPEL.az, CHAPEL.d);
  const y = height(x, z) - 0.1;
  const at = place(x, y, z, Math.atan2(-x, -z) + (CHAPEL.turn * Math.PI) / 180);
  // The nave runs away from the window; its long side shows a little.
  const nave = join(at, place(0, 0, -3.4, Math.PI / 2));
  box(soup, WALL, nave, 6.4, 3.0, 4.2, 0, 1.5, 0);
  for (let bx = -3.1; bx < 3.2; bx += 0.3) for (const side of [-1, 1]) box(soup, BOARD, nave, 0.045, 3.0, 0.04, bx, 1.5, side * 2.12);
  for (const side of [1, -1] as const) {
    box(soup, BOARD, nave, 7.0, 0.14, 3.35, 0, 4.0, side * 1.28, 0, side * 0.86);
    roofSnow(soup, nave, 7.1, 2.62, 3.05, 5.35, side, 0.36, 80 + side);
    for (const wx of [-1.7, 0.2, 2.1]) window_(soup, join(nave, place(0, 0, side * 2.02, side > 0 ? 0 : Math.PI)), wx, 1.45, 0.52, 1.05, { trim: 0xd8c4a0, arched: true, seed: 90 + Math.round(wx * 3) });
  }
  icicles(soup, nave, -3.4, 3.4, 2.82, 2.66, 33);
  for (const end of [-1, 1]) panel(soup, BOARD, join(nave, place(end * 3.2, 0, 0, (end * Math.PI) / 2)), [[-2.1, 2.95, 0], [2.1, 2.95, 0], [0, 5.3, 0]]);

  const tower = join(at, place(0, 0, 0.2));
  box(soup, WALL, tower, 2.1, 6.6, 2.1, 0, 3.3, 0);
  for (const dx of [-1.05, -0.62, -0.2, 0.2, 0.62, 1.05]) box(soup, BOARD, tower, 0.05, 6.6, 0.04, dx, 3.3, 1.07);
  for (const dx of [-1.08, 1.08]) box(soup, TRIM, tower, 0.13, 6.6, 0.13, dx, 3.3, 1.08);
  box(soup, TRIM, tower, 2.45, 0.14, 2.45, 0, 4.15, 0);
  lump(soup, SNOW, tower, 0, 4.28, 1.12, 1.2, 0.11, 0.18, 81);
  box(soup, TRIM, tower, 2.45, 0.16, 2.45, 0, 6.62, 0);
  // Belfry openings with a little warmth behind.
  window_(soup, join(tower, place(0, 0, 0.93)), 0, 5.95, 0.6, 0.55, { trim: 0xd8c4a0, arched: true, seed: 3 });
  // The door, its hood of snow and a lamp on each side.
  box(soup, { color: 0x3c2016 }, tower, 1.0, 1.7, 0.08, 0, 0.95, 1.09);
  soup.add(new CylinderGeometry(0.5, 0.5, 0.08, 18, 1, false, -Math.PI / 2, Math.PI), { color: 0x3c2016 }, join(tower, place(0, 1.8, 1.09, 0, -Math.PI / 2)));
  soup.add(new TorusGeometry(0.24, 0.07, 7, 18), { color: 0x2f6b42 }, join(tower, place(0, 1.55, 1.17)));
  for (const side of [1, -1] as const) {
    const hood = join(tower, place(0, 0, 1.35, Math.PI / 2));
    box(soup, BOARD, hood, 0.7, 0.07, 1.0, 0, 2.55, side * 0.4, 0, side * 0.62);
    roofSnow(soup, hood, 0.78, 0.85, 0.6, 2.9, side, 0.18, 83);
    lantern(soup, tower, v(side * 0.82, 1.55, 1.25), 0.22, 3);
  }

  // The face of the clock; its hands are drawn while the village is shown.
  const lamp = soup.lamp(4, 0);
  soup.add(new CylinderGeometry(0.62, 0.62, 0.04, 40), { color: 0x2a1c10, emit: [0xffe2ae, 1.05], light: lamp }, join(tower, place(0, 4.95, 1.1, 0, Math.PI / 2)));
  soup.add(new TorusGeometry(0.68, 0.085, 8, 40), TRIM, join(tower, place(0, 4.95, 1.13)));
  for (let i = 0; i < 12; i++) {
    const a = (i / 12) * Math.PI * 2;
    box(soup, { color: 0x241408 }, tower, i % 3 ? 0.035 : 0.06, i % 3 ? 0.08 : 0.14, 0.02, Math.sin(a) * 0.5, 4.95 + Math.cos(a) * 0.5, 1.13, 0, 0, -a);
  }
  lump(soup, SNOW, tower, 0, 5.69, 1.14, 0.48, 0.1, 0.12, 84);

  soup.add(new ConeGeometry(1.75, 3.4, 4, 1), { color: 0x4a3a44 }, join(tower, place(0, 8.4, 0, Math.PI / 4)));
  // Snow holds on the four faces of the spire, thinner toward the point.
  soup.add(new ConeGeometry(1.6, 2.5, 4, 1, true), SNOW, join(tower, place(0, 8.05, 0, Math.PI / 4, 0, 0, 1.06, 1, 1.06)));
  rod(soup, TRIM, tower, v(0, 10.0, 0), v(0, 10.8, 0), 0.04, 0.03, 6);
  rod(soup, TRIM, tower, v(-0.24, 10.52, 0), v(0.24, 10.52, 0), 0.032, 0.032, 6);
  lump(soup, { color: 0xd9a13a }, tower, 0, 10.0, 0, 0.14, 0.14, 0.14, 1, 0);
  soup.glow(v(0, 3.4, 2.2).applyMatrix4(tower), 0xffc680, 2.5, 8);

  const clock = v(0, 4.95, 1.16).applyMatrix4(tower);
  const [az] = angles(clock.x, clock.y, clock.z);
  const [bx, bz] = spot(az - 1.5, CHAPEL.d + 16);
  return { clock: [clock.x, clock.y, clock.z], radius: 0.62, burst: [bx, height(bx, bz) + 14, bz] };
}
