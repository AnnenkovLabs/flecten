/** Edge-aware denoise of the traced texels, padding around every chart, and PNG output. */
import { deflateSync } from "node:zlib";
import type { Atlas } from "../src/room/atlas";
import { RANGE } from "../src/room/glsl";
import type { Texels } from "./bake-samples";
import { STRIDE } from "./bake-trace";

export const encode = (light: number): number => Math.round(Math.sqrt(Math.min(1, Math.max(0, light / RANGE))) * 255);

/** A-trous filter guided by position and normal, so shade stays put at creases and contacts. */
function smooth(atlas: Atlas, texels: Texels, source: Float32Array, lookup: Int32Array, steps: number[], sigma: number): Float32Array {
  const channels = source.length / texels.pixel.length;
  let from = source;
  for (const step of steps) {
    const to = new Float32Array(from.length);
    const sum = new Float64Array(channels);
    for (let k = 0; k < texels.pixel.length; k++) {
      const id = texels.pixel[k]!;
      const x = id % atlas.width;
      const y = (id - x) / atlas.width;
      // World size of one texel here, from the chart.
      const rect = atlas.rects[texels.rect[k]!]!;
      let total = 0;
      sum.fill(0);
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
          const px = x + dx * step;
          const py = y + dy * step;
          if (px < rect.x || py < rect.y || px >= rect.x + rect.w || py >= rect.y + rect.h) continue;
          const j = lookup[py * atlas.width + px]!;
          if (j < 0) continue;
          let distance = 0;
          let facing = 0;
          for (let a = 0; a < 3; a++) {
            distance += (texels.position[j * 3 + a]! - texels.position[k * 3 + a]!) ** 2;
            facing += texels.normal[j * 3 + a]! * texels.normal[k * 3 + a]!;
          }
          const weight = Math.exp(-distance / (sigma * step) ** 2 - (dx * dx + dy * dy) / 4) * Math.max(0, facing) ** 12;
          total += weight;
          for (let c = 0; c < channels; c++) sum[c]! += from[j * channels + c]! * weight;
        }
      }
      for (let c = 0; c < channels; c++) to[k * channels + c] = total > 0 ? sum[c]! / total : from[k * channels + c]!;
    }
    from = to;
  }
  return from;
}

/** Final linear light per texel for both layers, and the direction most of it comes from. */
export function denoise(atlas: Atlas, texels: Texels, traced: Float32Array): [Float32Array, Float32Array, Float32Array] {
  const count = texels.pixel.length;
  const lookup = new Int32Array(atlas.width * atlas.height).fill(-1);
  texels.pixel.forEach((id, k) => (lookup[id] = k));
  const pick = (offsets: number[]): Float32Array => {
    const out = new Float32Array(count * offsets.length);
    for (let k = 0; k < count; k++) offsets.forEach((o, c) => (out[k * offsets.length + c] = traced[k * STRIDE + o]!));
    return out;
  };
  const direct = smooth(atlas, texels, pick([0, 1, 2, 6, 7, 8]), lookup, [1], 0.02);
  const indirect = smooth(atlas, texels, pick([3, 4, 5, 9, 10, 11]), lookup, [1, 2, 4], 0.05);
  const contact = smooth(atlas, texels, pick([12]), lookup, [1], 0.025);
  const layer = (from: number): Float32Array => {
    const out = new Float32Array(count * 3);
    for (let k = 0; k < count; k++) {
      for (let c = 0; c < 3; c++) out[k * 3 + c] = (direct[k * 6 + from + c]! + indirect[k * 6 + from + c]!) * contact[k]!;
    }
    return out;
  };
  return [layer(0), layer(3), smooth(atlas, texels, pick([13, 14, 15]), lookup, [1, 2, 4], 0.05)];
}

/** A direction, each axis from -1 to 1. */
export const axis = (value: number): number => Math.round((Math.min(1, Math.max(-1, value)) * 0.5 + 0.5) * 255);

/** Encodes to bytes and grows every chart into its padding, so filtering never meets black. */
export function dilate(atlas: Atlas, texels: Texels, light: Float32Array, code: (value: number) => number = encode): Uint8Array {
  const { width, height } = atlas;
  const out = new Uint8Array(width * height * 3);
  let filled = new Uint8Array(width * height);
  texels.pixel.forEach((id, k) => {
    filled[id] = 1;
    for (let c = 0; c < 3; c++) out[id * 3 + c] = code(light[k * 3 + c]!);
  });
  for (let pass = 0; pass < 6; pass++) {
    const next = filled.slice();
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const id = y * width + x;
        if (filled[id]) continue;
        let n = 0;
        let r = 0;
        let g = 0;
        let b = 0;
        for (const j of [x > 0 ? id - 1 : -1, x < width - 1 ? id + 1 : -1, id - width, id + width]) {
          if (j < 0 || j >= filled.length || !filled[j]) continue;
          n++;
          r += out[j * 3]!;
          g += out[j * 3 + 1]!;
          b += out[j * 3 + 2]!;
        }
        if (!n) continue;
        out[id * 3] = r / n;
        out[id * 3 + 1] = g / n;
        out[id * 3 + 2] = b / n;
        next[id] = 1;
      }
    }
    filled = next;
  }
  return out;
}

function chunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(data.length + 12);
  const view = new DataView(out.buffer);
  view.setUint32(0, data.length);
  out.set(new TextEncoder().encode(type), 4);
  out.set(data, 8);
  view.setUint32(data.length + 8, Bun.hash.crc32(out.subarray(4, data.length + 8)));
  return out;
}

/** 8-bit RGB with the Paeth filter, which suits smooth light. */
export function png(width: number, height: number, rgb: Uint8Array): Uint8Array {
  const stride = width * 3;
  const raw = new Uint8Array((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 4;
    for (let i = 0; i < stride; i++) {
      const a = i >= 3 ? rgb[y * stride + i - 3]! : 0;
      const b = y ? rgb[(y - 1) * stride + i]! : 0;
      const c = y && i >= 3 ? rgb[(y - 1) * stride + i - 3]! : 0;
      const pa = Math.abs(b - c);
      const pb = Math.abs(a - c);
      const pc = Math.abs(a + b - 2 * c);
      raw[y * (stride + 1) + 1 + i] = rgb[y * stride + i]! - (pa <= pb && pa <= pc ? a : pb <= pc ? b : c);
    }
  }
  const header = new Uint8Array(13);
  const view = new DataView(header.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  header.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10), chunk("IHDR", header), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", new Uint8Array())]);
}
