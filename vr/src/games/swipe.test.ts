import { expect, test } from "bun:test";
import { Quaternion, Vector3 } from "three";
import type { Sword } from "./blade";
import { type Aloft, createSwipes } from "./swipe";

const FRAME = 1 / 72;

const sword = (): Sword => ({
  base: new Vector3(),
  tip: new Vector3(),
  lastBase: new Vector3(),
  lastTip: new Vector3(),
  grip: new Vector3(),
  turn: new Quaternion(),
  speed: 0,
  live: true,
});

/** A level blade pointing forward through the cube plane at `x`. */
function pose(blade: Sword, x: number, y: number): void {
  blade.lastBase.copy(blade.base);
  blade.lastTip.copy(blade.tip);
  blade.grip.set(x, y, 0.6);
  blade.base.set(x, y, 0.515);
  blade.tip.set(x, y, -0.485);
  blade.speed = blade.tip.distanceTo(blade.lastTip) / FRAME;
}

const cube = (x: number, hand: 0 | 1, at = 1): Aloft => ({
  note: { at, hand, angle: 0, dot: false },
  bonus: false,
  position: new Vector3(x, 0, 0),
  turn: new Quaternion(),
});

/** Swings straight down at 5 m/s, the blades at these places (none leaves the hand out of it). */
function swing(cubes: Aloft[], xs: [number | undefined, number | undefined]) {
  const swords: [Sword, Sword] = [sword(), sword()];
  const swipes = createSwipes();
  const out: Array<[cube: number, hand: number, right: boolean]> = [];
  let left = [...cubes];
  const place = (y: number) => {
    for (let s = 0; s < 2; s++) pose(swords[s]!, xs[s] ?? 9, y);
  };
  place(0.6);
  for (let y = 0.6, at = 0.9; y > -0.6; y -= 5 * FRAME, at += FRAME) {
    place(y);
    const gone = new Set<Aloft>();
    swipes.take(left, swords, at, (hit, hand, _cut, right) => {
      out.push([cubes.indexOf(hit), hand, right]);
      gone.add(hit);
    });
    left = left.filter((c) => !gone.has(c));
  }
  return out.sort((a, b) => a[0] - b[0]);
}

test("two cubes side by side: parallel swings 15 cm off the middle both count", () => {
  for (const apart of [0.5, 0.6])
    for (const one of [-0.15, 0, 0.15])
      for (const two of [-0.15, 0, 0.15]) {
        const cubes = [cube(-apart / 2, 0), cube(apart / 2, 1)];
        expect(swing(cubes, [one - apart / 2, two + apart / 2])).toEqual([
          [0, 0, true],
          [1, 1, true],
        ]);
      }
});

test("the wrong blade spoils only a cube it goes through and has no business beside", () => {
  expect(swing([cube(0.3, 1)], [0.3, undefined])).toEqual([[0, 0, false]]);
  expect(swing([cube(0.3, 1)], [0.1, undefined])).toEqual([]);
  // Its own cube is due at the same moment: passing through the other one costs nothing.
  expect(swing([cube(0.3, 1), cube(-0.3, 0)], [0.3, undefined])).toEqual([]);
});

test("a hand takes its cubes in the order of the music", () => {
  // Both in the box of one swing; the later one is left for its own moment.
  const out = swing([cube(0, 0, 1.3), cube(0, 0, 1)], [0, undefined]);
  expect(out).toEqual([[1, 0, true]]);
});
