// One small tiling noise for every skin, flesh, splash and drip: value noise fine and coarse, cells and their luck.
import {
  DataTexture,
  LinearFilter,
  LinearMipmapLinearFilter,
  RepeatWrapping,
  RGBAFormat,
} from "three";
import { seeded } from "../random";

const SIZE = 256;
const CELLS = 18;

/** Smooth value noise that wraps, with `n` lattice points across. */
function lattice(n: number, random: () => number): (x: number, y: number) => number {
  const values = Array.from({ length: n * n }, random);
  const at = (i: number, j: number): number => values[(j % n) * n + (i % n)]!;
  return (x, y) => {
    const fx = (x * n) / SIZE;
    const fy = (y * n) / SIZE;
    const i = Math.floor(fx);
    const j = Math.floor(fy);
    const u = (fx - i) ** 2 * (3 - 2 * (fx - i));
    const v = (fy - j) ** 2 * (3 - 2 * (fy - j));
    const top = at(i, j) + (at(i + 1, j) - at(i, j)) * u;
    const low = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * u;
    return top + (low - top) * v;
  };
}

let shared: DataTexture | undefined;

export function noiseTexture(): DataTexture {
  if (shared) return shared;
  const random = seeded(77);
  const fine = lattice(64, random);
  const coarse = lattice(12, random);
  const middle = lattice(28, random);
  const points = Array.from({ length: CELLS * CELLS }, () => [random(), random(), random()]);
  const data = new Uint8Array(SIZE * SIZE * 4);
  const cell = SIZE / CELLS;
  for (let y = 0; y < SIZE; y++)
    for (let x = 0; x < SIZE; x++) {
      const i = Math.floor(x / cell);
      const j = Math.floor(y / cell);
      let near = 9;
      let luck = 0;
      for (let dy = -1; dy <= 1; dy++)
        for (let dx = -1; dx <= 1; dx++) {
          const p = points[((j + dy + CELLS) % CELLS) * CELLS + ((i + dx + CELLS) % CELLS)]!;
          const d = Math.hypot(x / cell - (i + dx + p[0]!), y / cell - (j + dy + p[1]!));
          if (d < near) {
            near = d;
            luck = p[2]!;
          }
        }
      const o = (y * SIZE + x) * 4;
      data[o] = fine(x, y) * 255;
      data[o + 1] = (coarse(x, y) * 0.66 + middle(x, y) * 0.34) * 255;
      data[o + 2] = Math.min(1, near) * 255;
      data[o + 3] = luck * 255;
    }
  shared = new DataTexture(data, SIZE, SIZE, RGBAFormat);
  shared.wrapS = shared.wrapT = RepeatWrapping;
  // Mipmapped, so that detail finer than a pixel fades to its mean instead of crawling.
  shared.magFilter = LinearFilter;
  shared.minFilter = LinearMipmapLinearFilter;
  shared.generateMipmaps = true;
  shared.anisotropy = 4;
  shared.needsUpdate = true;
  return shared;
}
