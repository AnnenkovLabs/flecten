/** From traced light to pictures: halos, a filmic curve, soft edges and WebP files. */
import { STRIDE } from "./town-worker";

export interface Painted {
  data: Float32Array;
  width: number;
  height: number;
}

/** Three box blurs make a near gaussian; `values` holds three channels. */
function blur(values: Float32Array, width: number, height: number, radius: number): Float32Array {
  let from = values;
  for (let pass = 0; pass < 3; pass++) {
    for (const [along, count, step, stride] of [[width, height, 1, width], [height, width, width, 1]] as const) {
      const to = new Float32Array(from.length);
      for (let line = 0; line < count; line++) {
        for (let c = 0; c < 3; c++) {
          let sum = 0;
          const at = (i: number): number => from[(line * stride + Math.min(along - 1, Math.max(0, i)) * step) * 3 + c]!;
          for (let i = -radius; i <= radius; i++) sum += at(i);
          for (let i = 0; i < along; i++) {
            to[(line * stride + i * step) * 3 + c] = sum / (radius * 2 + 1);
            sum += at(i + radius + 1) - at(i - radius);
          }
        }
      }
      from = to;
    }
  }
  return from;
}

/** Small soft halos round everything that shines, on whatever is painted beside it. */
export function bloom(painted: Painted): void {
  const { data, width, height } = painted;
  const shine = new Float32Array(width * height * 3);
  for (let i = 0; i < width * height; i++) for (let c = 0; c < 3; c++) shine[i * 3 + c] = Math.min(2, data[i * STRIDE + 4 + c]!);
  const tight = blur(shine, width, height, 2);
  const wide = blur(shine, width, height, 9);
  for (let i = 0; i < width * height; i++) {
    const alpha = data[i * STRIDE + 3]!;
    for (let c = 0; c < 3; c++) data[i * STRIDE + c]! += (tight[i * 3 + c]! * 0.22 + wide[i * 3 + c]! * 0.3) * alpha;
  }
}

const srgb = (x: number): number => (x <= 0.0031308 ? x * 12.92 : 1.055 * x ** (1 / 2.4) - 0.055);

/** RGBA bytes: the curve works on brightness so flames keep their hue, and colour spreads past the edges. */
export function tone(painted: Painted): Uint8Array {
  const { data, width, height } = painted;
  const out = new Uint8Array(width * height * 4);
  const rgb = [0, 0, 0];
  for (let i = 0; i < width * height; i++) {
    const alpha = data[i * STRIDE + 3]!;
    if (alpha === 0) continue;
    for (let c = 0; c < 3; c++) rgb[c] = data[i * STRIDE + c]! / alpha;
    const light = 0.2126 * rgb[0]! + 0.7152 * rgb[1]! + 0.0722 * rgb[2]!;
    const curved = (light * (2.51 * light + 0.03)) / (light * (2.43 * light + 0.59) + 0.14);
    const gain = curved / Math.max(light, 1e-6);
    const peak = Math.max(...rgb) * gain;
    // Past white a colour can only grow paler.
    const pale = peak > 1 ? (peak - 1) / peak : 0;
    const dither = (((i % width) * 0.7548776662 + Math.floor(i / width) * 0.569840296) % 1) - 0.5;
    for (let c = 0; c < 3; c++) {
      const value = Math.min(1, rgb[c]! * gain);
      out[i * 4 + c] = Math.round(Math.min(255, Math.max(0, srgb(value + (1 - value) * pale) * 255 + dither)));
    }
    out[i * 4 + 3] = Math.round(alpha * 255);
  }
  // Mipmaps and filtering read past the edge of a shape: give those texels the neighbour's colour.
  let edge = new Uint8Array(width * height);
  for (let i = 0; i < edge.length; i++) edge[i] = out[i * 4 + 3] ? 1 : 0;
  for (let pass = 0; pass < 8; pass++) {
    const next = edge.slice();
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const i = y * width + x;
        if (edge[i]) continue;
        for (const j of [x > 0 ? i - 1 : i, x < width - 1 ? i + 1 : i, y > 0 ? i - width : i, y < height - 1 ? i + width : i]) {
          if (!edge[j]) continue;
          out.copyWithin(i * 4, j * 4, j * 4 + 3);
          next[i] = 1;
          break;
        }
      }
    }
    edge = next;
  }
  return out;
}

/** Shelves of equal width; returns where each patch went. Red is coverage, green the bulb's phase. */
export function packMask(patches: Array<{ rect: [number, number, number, number]; pixels: Uint8Array }>): { pixels: Uint8Array; width: number; height: number; places: Array<[number, number]> } {
  const width = 1024;
  const places: Array<[number, number]> = new Array(patches.length);
  let [x, y, row] = [0, 0, 0];
  for (const i of patches.map((_, i) => i).sort((a, b) => patches[b]!.rect[3] - patches[a]!.rect[3])) {
    const [, , w, h] = patches[i]!.rect;
    if (w > width) throw new Error(`a lit patch is ${w} pixels wide`);
    if (x + w > width) [x, y, row] = [0, y + row + 1, 0];
    places[i] = [x, y];
    x += w + 1;
    row = Math.max(row, h);
  }
  const height = y + row + 1;
  const pixels = new Uint8Array(width * height * 4);
  patches.forEach((patch, i) => {
    const [, , w, h] = patch.rect;
    const [px, py] = places[i]!;
    for (let j = 0; j < h; j++) {
      for (let k = 0; k < w; k++) {
        const to = ((py + j) * width + px + k) * 4;
        pixels[to] = patch.pixels[(j * w + k) * 2]!;
        pixels[to + 1] = patch.pixels[(j * w + k) * 2 + 1]!;
        pixels[to + 3] = 255;
      }
    }
  });
  return { pixels, width, height, places };
}

export async function save(path: string, pixels: Uint8Array, width: number, height: number, exact = false): Promise<void> {
  const quality = exact ? ["-define", "webp:lossless=true"] : ["-quality", "90", "-define", "webp:alpha-quality=100", "-define", "webp:method=6"];
  const magick = Bun.spawn(["magick", "-size", `${width}x${height}`, "-depth", "8", "rgba:-", ...quality, "-define", "webp:exact=true", path], { stdin: pixels, stderr: "inherit" });
  if ((await magick.exited) !== 0) throw new Error(`could not write ${path}`);
}
