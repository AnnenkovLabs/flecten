/** Two independent tiling value-noise fields in red and green, sampled by the fire shaders. */
import {
  DataTexture,
  LinearFilter,
  LinearMipmapLinearFilter,
  RepeatWrapping,
  RGBAFormat,
} from "three";
import { seeded } from "./geometry";

const SIZE = 256;

/** `period` lattice cells across, so the field wraps without a seam. */
function field(seed: number): Float32Array {
  const random = seeded(seed);
  const out = new Float32Array(SIZE * SIZE);
  for (const [period, weight] of [
    [8, 0.55],
    [16, 0.3],
    [32, 0.15],
  ] as const) {
    const lattice = Float32Array.from({ length: period * period }, () => random());
    const at = (x: number, y: number): number => lattice[(x % period) + (y % period) * period]!;
    for (let y = 0; y < SIZE; y++) {
      for (let x = 0; x < SIZE; x++) {
        const px = (x / SIZE) * period;
        const py = (y / SIZE) * period;
        const ix = Math.floor(px);
        const iy = Math.floor(py);
        const fx = (px - ix) ** 2 * (3 - 2 * (px - ix));
        const fy = (py - iy) ** 2 * (3 - 2 * (py - iy));
        const low = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * fx;
        const high = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * fx;
        out[x + y * SIZE]! += (low + (high - low) * fy) * weight;
      }
    }
  }
  return out;
}

let texture: DataTexture | undefined;
export function noiseTexture(): DataTexture {
  if (texture) return texture;
  const [a, b] = [field(5), field(97)];
  const data = new Uint8Array(SIZE * SIZE * 4);
  for (let i = 0; i < SIZE * SIZE; i++) data.set([a[i]! * 255, b[i]! * 255, 0, 255], i * 4);
  texture = new DataTexture(data, SIZE, SIZE, RGBAFormat);
  texture.wrapS = texture.wrapT = RepeatWrapping;
  texture.magFilter = LinearFilter;
  texture.minFilter = LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}
