/** The slopes: how high they are, what is trodden into the snow, the pond, the brook and the far mountains. */
import { BufferGeometry, Float32BufferAttribute, Matrix4 } from "three";
import { noise, swell } from "./town-noise";
import { at, BROOK, PATHS, POND, SLEDGE_WAY, type Spot } from "./town-plan";
import { lump, SNOW } from "./town-shapes";
import type { Soup } from "./town-soup";

/** Height against distance, relative to the eye: down below the sill, then climbing away. */
const PROFILE: ReadonlyArray<readonly [number, number]> = [[0, -9], [10, -6.6], [17, -3.9], [24, -2.9], [31, -2.4], [40, -1.3], [50, 0.6], [62, 3.2], [80, 7], [110, 10.5], [170, 14], [260, 20], [360, 18], [460, -10]];

const pondAt = at(POND.az, POND.d);
export const POND_AT = pondAt;

function profile(d: number): number {
  let i = 1;
  while (i < PROFILE.length - 1 && d > PROFILE[i]![0]) i++;
  const [d0, h0] = PROFILE[i - 1]!;
  const [d1, h1] = PROFILE[i]!;
  const t = (d - d0) / (d1 - d0);
  return h0 + (h1 - h0) * t;
}

/** Distance to a polyline and how far along it. */
export function near(line: Spot[], x: number, z: number): [distance: number, along: number, side: number] {
  let best = Infinity;
  let at_ = 0;
  let side = 0;
  let run = 0;
  for (let i = 1; i < line.length; i++) {
    const [ax, az] = line[i - 1]!;
    const [bx, bz] = line[i]!;
    const dx = bx - ax;
    const dz = bz - az;
    const length = Math.hypot(dx, dz);
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (length * length)));
    const distance = Math.hypot(x - ax - dx * t, z - az - dz * t);
    if (distance < best) {
      best = distance;
      at_ = run + t * length;
      side = Math.sign(dx * (z - az) - dz * (x - ax));
    }
    run += length;
  }
  return [best, at_, side];
}

const pondness = (x: number, z: number): number => Math.hypot((x - pondAt[0]) / POND.rx, (z - pondAt[1]) / POND.rz);

function base(x: number, z: number): number {
  const d = Math.hypot(x, z);
  const bumps = swell(x / 13, z / 13) * Math.min(1.3, d * 0.028) + swell(x / 4.2 + 9, z / 4.2) * 0.22;
  const hills = Math.max(0, d - 90) * 0.045 * swell(x / 75 + 3, z / 75) * 2;
  return profile(d) + bumps + hills;
}

export const pondLevel = base(pondAt[0], pondAt[1]) - 0.15;

export function height(x: number, z: number): number {
  let h = base(x, z);
  const [brook] = near(BROOK, x, z);
  if (brook < 2.2) h -= 0.75 * (1 - Math.max(0, (brook - 0.7) / 1.5)) ** 2;
  const pond = pondness(x, z);
  if (pond < 1.5) h += (pondLevel - h) * Math.min(1, (1.5 - pond) / 0.45);
  return h;
}

/** What the snow looks like at a point: its colour, and how much light the tread soaks up. */
export function tread(x: number, z: number): [r: number, g: number, b: number] {
  let shade = 1;
  for (let i = 0; i < PATHS.length; i++) {
    const [distance, along, side] = near(PATHS[i]!, x, z);
    if (distance > 1.3) continue;
    const ragged = distance + (noise(x * 2.3, z * 2.3) - 0.5) * 0.45;
    if (ragged < 0.55) shade = Math.min(shade, 0.8 + 0.18 * noise(x * 6, z * 6));
    // Footprints, left and right by turns, beside the trodden way.
    const step = along / 0.46 + noise(along * 1.3, i) * 0.25;
    const wander = (noise(along * 0.35, i + 7) - 0.5) * 0.3;
    const beside = distance - 0.98 - wander - (Math.floor(step) % 2) * 0.2;
    if (i % 2 === 0 && side > 0 && Math.hypot(beside / 0.09, ((step % 1) - 0.5) / 0.27) < 1) shade = Math.min(shade, 0.66);
    if (i === SLEDGE_WAY && side < 0 && (Math.abs(distance - 0.85) < 0.055 || Math.abs(distance - 1.22) < 0.055)) shade = Math.min(shade, 0.66);
  }
  const speck = 1 + (noise(x * 1.7, z * 1.7) - 0.5) * 0.07 + (noise(x * 0.23, z * 0.23) - 0.5) * 0.1;
  return [shade * speck, shade * speck, shade * speck];
}

/** Which layers a piece of ground at this distance is painted on; they overlap a little. */
const bands = (d: number): number => (d < 31 ? 1 : 0) | (d > 27 && d < 46 ? 2 : 0) | (d > 42 && d < 86 ? 4 : 0) | (d > 78 ? 8 : 0);

function field(soup: Soup, distances: number[], columns: number, heightOf: (x: number, z: number) => number, kind: "ground" | "rock", color: number, layers: (d: number) => number): void {
  const from = -78;
  const to = 78;
  const points = distances.map((d) =>
    Array.from({ length: columns + 1 }, (_, i) => {
      const [x, z] = at(from + ((to - from) * i) / columns, d);
      return [x, heightOf(x, z), z] as const;
    }),
  );
  const normalAt = (x: number, z: number): [number, number, number] => {
    const e = Math.max(0.12, Math.hypot(x, z) * 0.004);
    const nx = heightOf(x - e, z) - heightOf(x + e, z);
    const nz = heightOf(x, z - e) - heightOf(x, z + e);
    const length = Math.hypot(nx, 2 * e, nz);
    return [nx / length, (2 * e) / length, nz / length];
  };
  const normals = points.map((row) => row.map(([x, , z]) => normalAt(x, z)));
  for (let j = 0; j < distances.length - 1; j++) {
    const bits = layers((distances[j]! + distances[j + 1]!) / 2);
    const position: number[] = [];
    const normal: number[] = [];
    for (let i = 0; i < columns; i++) {
      for (const [a, b] of [[j, i], [j, i + 1], [j + 1, i + 1], [j, i], [j + 1, i + 1], [j + 1, i]] as const) {
        position.push(...points[a]![b]!);
        normal.push(...normals[a]![b]!);
      }
    }
    const strip = new BufferGeometry();
    strip.setAttribute("position", new Float32BufferAttribute(position, 3));
    strip.setAttribute("normal", new Float32BufferAttribute(normal, 3));
    soup.layer = bits;
    soup.add(strip, { color, kind });
  }
}

export function buildGround(soup: Soup): void {
  const distances: number[] = [];
  for (let d = 7; d < 440; d += Math.max(0.22, d * 0.011)) distances.push(d);
  field(soup, distances, 560, height, "ground", 0xdde5f8, bands);

  const far: number[] = [];
  for (let d = 650; d < 1500; d += 9) far.push(d);
  const peaks = (x: number, z: number): number => {
    const d = Math.hypot(x, z);
    const ridge = (scale: number, shift: number) => 1 - Math.abs(noise(x / scale + shift, z / scale) * 2 - 1);
    const rise = Math.max(0, 1 - Math.abs(d - 1050) / 420);
    return -30 + rise ** 0.8 * (ridge(330, 4) ** 2 * 150 + ridge(130, 11) ** 2 * 52 + ridge(52, 2) * 16 + ridge(21, 8) * 5);
  };
  field(soup, far, 420, peaks, "rock", 0x6f6a8c, () => 16);

  // The frozen pond and the dark water of the brook.
  soup.layer = 1;
  const [px, pz] = pondAt;
  const ice: number[] = [];
  const rim = (i: number): [number, number, number] => {
    const a = (i / 40) * Math.PI * 2;
    const wobble = 1 + (noise(Math.cos(a) * 3, Math.sin(a) * 3) - 0.5) * 0.22;
    return [px + Math.cos(a) * POND.rx * wobble, pondLevel + 0.02, pz - Math.sin(a) * POND.rz * wobble];
  };
  for (let i = 0; i < 40; i++) ice.push(px, pondLevel + 0.02, pz, ...rim(i), ...rim(i + 1));
  // Snow shovelled into a low rim round the ice.
  for (let i = 0; i < 40; i++) {
    const [x, , z] = rim(i + 0.5);
    lump(soup, SNOW, new Matrix4(), x, pondLevel, z, 0.55 + noise(i, 3) * 0.35, 0.16 + noise(i, 9) * 0.12, 0.5, i + 1);
  }
  const sheet = new BufferGeometry();
  sheet.setAttribute("position", new Float32BufferAttribute(ice, 3));
  sheet.computeVertexNormals();
  soup.add(sheet, { color: 0x3a5a86, kind: "ice" });

  for (let i = 1; i < BROOK.length; i++) {
    const [ax, az] = BROOK[i - 1]!;
    const [bx, bz] = BROOK[i]!;
    const length = Math.hypot(bx - ax, bz - az);
    const side = [(-(bz - az) / length) * 0.66, ((bx - ax) / length) * 0.66] as const;
    const pieces = Math.ceil(length / 0.6);
    const water: number[] = [];
    // Flat across, meandering a little; its edges run into the banks.
    const corner = (t: number, k: number): [number, number, number] => {
      const x = ax + (bx - ax) * t;
      const z = az + (bz - az) * t;
      const wide = k * (0.8 + noise(x * 0.7, z * 0.7) * 0.7);
      return [x + side[0] * wide, height(x, z) + 0.2, z + side[1] * wide];
    };
    for (let p = 0; p < pieces; p++) {
      const t = p / pieces;
      const u = (p + 1) / pieces;
      water.push(...corner(t, -1), ...corner(t, 1), ...corner(u, 1), ...corner(t, -1), ...corner(u, 1), ...corner(u, -1));
    }
    const geometry = new BufferGeometry();
    geometry.setAttribute("position", new Float32BufferAttribute(water, 3));
    geometry.computeVertexNormals();
    soup.layer = bands(Math.hypot(ax, az)) | bands(Math.hypot(bx, bz));
    soup.add(geometry, { color: 0x14284a, kind: "water" });
  }
}
