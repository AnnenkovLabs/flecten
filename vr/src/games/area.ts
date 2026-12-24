/** The free floor around the person, from the headset's play area outline (floor coordinates). */

export interface Point {
  x: number;
  z: number;
}

/** Distance from a point to the nearest edge; negative outside. */
export function clearance(outline: ReadonlyArray<Point>, x: number, z: number): number {
  let inside = false;
  let nearest = Number.POSITIVE_INFINITY;
  for (let i = 0, j = outline.length - 1; i < outline.length; j = i++) {
    const a = outline[i]!;
    const b = outline[j]!;
    if (a.z > z !== b.z > z && x < ((b.x - a.x) * (z - a.z)) / (b.z - a.z) + a.x) inside = !inside;
    const dx = b.x - a.x;
    const dz = b.z - a.z;
    const t = Math.max(
      0,
      Math.min(1, ((x - a.x) * dx + (z - a.z) * dz) / (dx * dx + dz * dz || 1)),
    );
    nearest = Math.min(nearest, Math.hypot(x - a.x - dx * t, z - a.z - dz * t));
  }
  return inside ? nearest : -nearest;
}

/** How much room there is where the person is. Without an outline it is assumed to be a normal one. */
export function roomAround(outline: ReadonlyArray<Point> | undefined, at: Point): number {
  if (!outline || outline.length < 3) return 1.1;
  return Math.max(0.3, clearance(outline, at.x, at.z));
}
