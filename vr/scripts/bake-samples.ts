/** Which point of which surface every lightmap texel stands for. */
import type { Atlas } from "../src/room/atlas";

export interface Texels {
  /** Atlas pixel index of each sample. */
  pixel: Uint32Array;
  rect: Uint16Array;
  position: Float32Array;
  normal: Float32Array;
  away: Uint8Array;
}

export function sampleAtlas(atlas: Atlas): Texels {
  const { width, height } = atlas;
  const owner = new Int32Array(width * height).fill(-1);
  const strength = new Uint8Array(width * height);
  const pixel: number[] = [];
  const rectOf: number[] = [];
  const position: number[] = [];
  const normal: number[] = [];
  const away: number[] = [];
  atlas.rects.forEach((rect, r) => {
    for (const part of rect.parts) {
      const uv = part.getAttribute(rect.uv);
      const p = part.getAttribute("position");
      const n = part.getAttribute("normal");
      const index = part.getIndex()!;
      for (let t = 0; t < index.count; t += 3) {
        const v = [index.getX(t), index.getX(t + 1), index.getX(t + 2)] as const;
        const x = v.map((i) => uv.getX(i) * width - 0.5);
        const y = v.map((i) => uv.getY(i) * height - 0.5);
        const det = (y[1]! - y[2]!) * (x[0]! - x[2]!) + (x[2]! - x[1]!) * (y[0]! - y[2]!);
        if (Math.abs(det) < 1e-9) continue;
        for (let py = Math.floor(Math.min(...y)) - 1; py <= Math.ceil(Math.max(...y)) + 1; py++) {
          for (let px = Math.floor(Math.min(...x)) - 1; px <= Math.ceil(Math.max(...x)) + 1; px++) {
            if (px < rect.x || py < rect.y || px >= rect.x + rect.w || py >= rect.y + rect.h) continue;
            let a = ((y[1]! - y[2]!) * (px - x[2]!) + (x[2]! - x[1]!) * (py - y[2]!)) / det;
            let b = ((y[2]! - y[0]!) * (px - x[2]!) + (x[0]! - x[2]!) * (py - y[2]!)) / det;
            let c = 1 - a - b;
            const inside = a >= -1e-3 && b >= -1e-3 && c >= -1e-3;
            const id = py * width + px;
            const rank = inside ? 2 : 1;
            if (strength[id]! >= rank) continue;
            if (!inside) {
              // Just outside the edge: take the nearest point of the triangle.
              a = Math.max(0, a);
              b = Math.max(0, b);
              c = Math.max(0, c);
              const sum = a + b + c;
              const nx = x[0]! * (a / sum) + x[1]! * (b / sum) + x[2]! * (c / sum);
              const ny = y[0]! * (a / sum) + y[1]! * (b / sum) + y[2]! * (c / sum);
              if (Math.hypot(nx - px, ny - py) > 1.5) continue;
              a /= sum;
              b /= sum;
              c /= sum;
            }
            strength[id] = rank;
            let k = owner[id]!;
            if (k < 0) {
              k = owner[id] = pixel.length;
              pixel.push(id);
              rectOf.push(r);
              away.push(rect.away ? 1 : 0);
              position.push(0, 0, 0);
              normal.push(0, 0, 0);
            }
            for (let axis = 0; axis < 3; axis++) {
              position[k * 3 + axis] = p.getComponent(v[0], axis) * a + p.getComponent(v[1], axis) * b + p.getComponent(v[2], axis) * c;
              normal[k * 3 + axis] = n.getComponent(v[0], axis) * a + n.getComponent(v[1], axis) * b + n.getComponent(v[2], axis) * c;
            }
          }
        }
      }
    }
  });
  return {
    pixel: Uint32Array.from(pixel), rect: Uint16Array.from(rectOf), position: Float32Array.from(position),
    normal: Float32Array.from(normal), away: Uint8Array.from(away),
  };
}
