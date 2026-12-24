import { BufferGeometry, Color, Float32BufferAttribute, Vector3 } from "three";

/** Seeded, so the bake and the browser build the very same room. */
export function seeded(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Grid over two parameter lists; `at` writes position and normal. Front face is du x dv. */
export function surface(
  us: number[],
  vs: number[],
  at: (u: number, v: number, position: Vector3, normal: Vector3) => void,
  keep: (i: number, j: number) => boolean = () => true,
): BufferGeometry {
  const position = new Vector3();
  const normal = new Vector3();
  const positions: number[] = [];
  const normals: number[] = [];
  const index: number[] = [];
  for (const v of vs) {
    for (const u of us) {
      at(u, v, position, normal);
      positions.push(position.x, position.y, position.z);
      normals.push(normal.x, normal.y, normal.z);
    }
  }
  const row = us.length;
  for (let j = 0; j < vs.length - 1; j++) {
    for (let i = 0; i < row - 1; i++) {
      if (!keep(i, j)) continue;
      const a = j * row + i;
      index.push(a, a + 1, a + row + 1, a, a + row + 1, a + row);
    }
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(positions, 3));
  geometry.setAttribute("normal", new Float32BufferAttribute(normals, 3));
  geometry.setIndex(index);
  return geometry;
}

export function steps(from: number, to: number, cell: number): number[] {
  const count = Math.max(1, Math.ceil((to - from) / cell - 1e-6));
  return Array.from({ length: count + 1 }, (_, i) => from + ((to - from) * i) / count);
}

/** Steps through the breakpoints, with a row `edge` metres inside every break for contact shade. */
export function graded(breaks: number[], cell: number, edge = 0.045): number[] {
  const out: number[] = [breaks[0]!];
  for (let i = 0; i < breaks.length - 1; i++) {
    const a = breaks[i]!;
    const b = breaks[i + 1]!;
    if (b - a > edge * 4) out.push(a + edge, ...steps(a + edge * 2, b - edge * 2, cell), b - edge);
    else out.push(...steps(a, b, cell).slice(1, -1));
    out.push(b);
  }
  return out;
}

const AXES = [
  [0, 2, 1],
  [1, 0, 2],
  [2, 1, 0],
] as const;

/** A box with generous rounded edges, subdivided finely enough to hold baked light. */
export function softBox(
  w: number,
  h: number,
  d: number,
  radius: number,
  cell = 0.08,
): BufferGeometry[] {
  const half = [w / 2, h / 2, d / 2] as const;
  const r = Math.min(radius, w / 2, h / 2, d / 2);
  // A bevel this small is invisible; a plain box costs a ninth of the triangles.
  const flat = r < 0.008;
  const along = (size: number): number[] => {
    const inner = size - r;
    const middle = inner > 1e-4 ? steps(-inner, inner, cell) : [0];
    // A tight bevel reads fine with one facet; books and frames do not need a second row.
    if (flat) return inner > 1e-4 ? steps(-size, size, cell) : [-size, size];
    const round = r < 0.018 ? [] : r < 0.045 ? [0.6] : [0.4, 0.75];
    return [
      -size,
      ...round.map((k) => -inner - r * k).reverse(),
      ...middle,
      ...round.map((k) => inner + r * k),
      size,
    ];
  };
  const faces: BufferGeometry[] = [];
  for (const [a, b, c] of AXES) {
    for (const sign of [1, -1]) {
      // The face points along du x dv, so the two swap with the side.
      const us = along(half[sign > 0 ? c : b]);
      const vs = along(half[sign > 0 ? b : c]);
      faces.push(
        surface(us, vs, (u, v, position, normal) => {
          const p = [0, 0, 0];
          p[a] = sign * half[a];
          p[sign > 0 ? c : b] = u;
          p[sign > 0 ? b : c] = v;
          const q = p.map((value, k) => Math.max(-(half[k]! - r), Math.min(half[k]! - r, value)));
          if (flat) {
            normal.set(0, 0, 0).setComponent(a, sign);
            position.set(p[0]!, p[1]!, p[2]!);
            return;
          }
          normal.set(p[0]! - q[0]!, p[1]! - q[1]!, p[2]! - q[2]!).normalize();
          position.set(q[0]!, q[1]!, q[2]!).addScaledVector(normal, r);
        }),
      );
    }
  }
  return faces;
}

/** Surface of revolution around y from a [radius, height] profile running bottom to top. */
export function lathe(
  profile: ReadonlyArray<readonly [number, number]>,
  segments: number,
  wobble: (angle: number, y: number) => number = () => 1,
): BufferGeometry {
  const last = profile.length - 1;
  const geometry = surface(
    profile.map((_, i) => i),
    steps(0, Math.PI * 2, (Math.PI * 2) / segments),
    (i, angle, position, normal) => {
      const [radius, y] = profile[i]!;
      const k = wobble(angle, y);
      position.set(Math.cos(angle) * radius * k, y, Math.sin(angle) * radius * k);
      const [r0, y0] = profile[Math.max(0, i - 1)]!;
      const [r1, y1] = profile[Math.min(last, i + 1)]!;
      const length = Math.hypot(r1 - r0, y1 - y0) || 1;
      const out = (y1 - y0) / length;
      normal.set(Math.cos(angle) * out, -(r1 - r0) / length, Math.sin(angle) * out);
    },
  );
  return geometry;
}

const colour = new Color();
export function paint(geometry: BufferGeometry, hex: number, shade?: (p: Vector3) => number): void {
  const position = geometry.getAttribute("position");
  const out = new Float32Array(position.count * 3);
  const p = new Vector3();
  colour.setHex(hex);
  for (let i = 0; i < position.count; i++) {
    const k = shade ? shade(p.fromBufferAttribute(position, i)) : 1;
    out.set([colour.r * k, colour.g * k, colour.b * k], i * 3);
  }
  geometry.setAttribute("color", new Float32BufferAttribute(out, 3));
}

/** Box-projected uvs in metres; `turn` runs the grain along the other axis. */
export function project(geometry: BufferGeometry, tile: number, turn: boolean): void {
  const position = geometry.getAttribute("position");
  const normal = geometry.getAttribute("normal");
  const uv = new Float32Array(position.count * 2);
  for (let i = 0; i < position.count; i++) {
    const nx = Math.abs(normal.getX(i));
    const ny = Math.abs(normal.getY(i));
    const nz = Math.abs(normal.getZ(i));
    const x = position.getX(i);
    const y = position.getY(i);
    const z = position.getZ(i);
    let u = x;
    let v = y;
    if (ny >= nx && ny >= nz) v = z;
    else if (nx >= nz) u = z;
    uv[i * 2] = (turn ? v : u) / tile;
    uv[i * 2 + 1] = (turn ? u : v) / tile;
  }
  geometry.setAttribute("uv", new Float32BufferAttribute(uv, 2));
}
