/** Value noise for the painter's hills, drifts and speckle. */
function hash(x: number, y: number): number {
  let h = (x * 374761393 + y * 668265263) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

export function noise(x: number, y: number): number {
  const ix = Math.floor(x);
  const iy = Math.floor(y);
  const fx = x - ix;
  const fy = y - iy;
  const u = fx * fx * (3 - 2 * fx);
  const w = fy * fy * (3 - 2 * fy);
  const low = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * u;
  const high = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * u;
  return low + (high - low) * w;
}

/** Three octaves, about -1 to 1. */
export function swell(x: number, y: number): number {
  return (noise(x, y) - 0.5) * 1.1 + (noise(x * 2.1 + 17, y * 2.1) - 0.5) * 0.6 + (noise(x * 4.3, y * 4.3 + 31) - 0.5) * 0.3;
}
