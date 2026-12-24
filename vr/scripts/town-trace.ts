/** Light on the village: moon with soft shadows, blue sky, warm lamps, reflections on ice, air by depth. */
import { type Box3, BufferAttribute, BufferGeometry, DoubleSide, Ray, Triangle, Vector3 } from "three";
import { MeshBVH } from "three-mesh-bvh";
import { direction } from "../src/room/outside/projection";
import { tread } from "./town-ground";
import { noise } from "./town-noise";
import { KINDS, type Soup } from "./town-soup";

export interface Sample {
  /** Linear light that reaches the eye, and the part of it that is a lamp's own shine. */
  color: [number, number, number];
  shine: [number, number, number];
  lamp: number;
  phase: number;
}

/** Toward the key light: from the upper left, behind the person, so the fronts are lit. */
const KEY = new Vector3(-0.55, 0.52, 0.64).normalize();
const KEY_COLOR = [0.2, 0.3, 0.66] as const;
/** Toward the moon one can see, which rims whatever it can reach. */
const MOON = new Vector3(...direction(19, 13));
const MOON_COLOR = [0.17, 0.22, 0.45] as const;
const AIR = [0.07, 0.058, 0.185] as const;
const CELL = 8;
/** How much of the cold light the snow gives back: less on the open slopes, so the window never outshines the room. */
const OPEN_SNOW = [0.7, 0.68, 0.6] as const;
const ROOF_SNOW = [0.82, 0.8, 0.73] as const;

export function sky(y: number): [number, number, number] {
  const up = Math.max(0, y);
  const low = Math.max(0, 1 - up * 3.2);
  return [0.045 + low * 0.11, 0.07 + low * 0.03, 0.25 - low * 0.02];
}

function treeOf(position: Float32Array): MeshBVH {
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(position, 3));
  return new MeshBVH(geometry, { indirect: true });
}

export function createTracer(soup: Soup) {
  const position = Float32Array.from(soup.position);
  const all = treeOf(position);
  /** One tree per painted layer, and which triangle of the heap each of its triangles is. */
  const layers = new Map<number, { tree: MeshBVH; ids: Uint32Array } | undefined>();
  const layer = (bit: number) => {
    if (layers.has(bit)) return layers.get(bit);
    const ids = soup.layers.flatMap((bits, i) => (bits & bit ? [i] : []));
    const own = new Float32Array(ids.length * 9);
    ids.forEach((id, i) => own.set(position.subarray(id * 9, id * 9 + 9), i * 9));
    const made = ids.length ? { tree: treeOf(own), ids: Uint32Array.from(ids) } : undefined;
    layers.set(bit, made);
    return made;
  };

  const grid = new Map<string, number[]>();
  soup.glows.forEach((glow, i) => {
    const [x, , z] = glow.position;
    for (let gx = Math.floor((x - glow.radius) / CELL); gx <= Math.floor((x + glow.radius) / CELL); gx++) {
      for (let gz = Math.floor((z - glow.radius) / CELL); gz <= Math.floor((z + glow.radius) / CELL); gz++) {
        const key = `${gx},${gz}`;
        (grid.get(key) ?? grid.set(key, []).get(key)!).push(i);
      }
    }
  });

  const ray = new Ray();
  const met = new Vector3();
  let within = 0;
  const blocker = {
    intersectsBounds: (box: Box3): boolean => ray.intersectBox(box, met) !== null && (box.containsPoint(ray.origin) || met.distanceToSquared(ray.origin) < within),
    intersectsTriangle: (t: { a: Vector3; b: Vector3; c: Vector3 }): boolean => ray.intersectTriangle(t.a, t.b, t.c, false, met) !== null && met.distanceToSquared(ray.origin) < within,
  };
  const clear = (from: Vector3, toward: Vector3, distance: number): boolean => {
    ray.origin.copy(from);
    ray.direction.copy(toward);
    within = distance * distance;
    return !all.shapecast(blocker);
  };

  const triangle = new Triangle();
  const bary = new Vector3();
  const p = new Vector3();
  const n = new Vector3();
  const away = new Vector3();
  const toward = new Vector3();
  const start = new Vector3();
  const tangent = new Vector3();
  const bitangent = new Vector3();
  const mirrorRay = new Ray();

  const emitted = (id: number): [number, number, number] => [soup.emit[id * 3]!, soup.emit[id * 3 + 1]!, soup.emit[id * 3 + 2]!];

  /** What a ray that bounced or mirrored sees, roughly. */
  function glimpse(from: Vector3, toward_: Vector3): [number, number, number] {
    mirrorRay.origin.copy(from);
    mirrorRay.direction.copy(toward_);
    const hit = all.raycastFirst(mirrorRay, DoubleSide);
    if (!hit) return sky(toward_.y);
    const id = hit.faceIndex!;
    const [r, g, b] = emitted(id);
    const c = soup.color;
    return [r + c[id * 9]! * 0.05, g + c[id * 9 + 1]! * 0.07, b + c[id * 9 + 2]! * 0.17];
  }

  /** `random` gives numbers from 0 to 1, a fresh one each call. */
  function shade(id: number, hit: Vector3, view: Vector3, distance: number, random: () => number): Sample {
    triangle.a.fromArray(position, id * 9);
    triangle.b.fromArray(position, id * 9 + 3);
    triangle.c.fromArray(position, id * 9 + 6);
    triangle.getBarycoord(hit, bary);
    const mix = (source: number[], out: Vector3): Vector3 => {
      const at = id * 9;
      return out.set(
        source[at]! * bary.x + source[at + 3]! * bary.y + source[at + 6]! * bary.z,
        source[at + 1]! * bary.x + source[at + 4]! * bary.y + source[at + 7]! * bary.z,
        source[at + 2]! * bary.x + source[at + 5]! * bary.y + source[at + 8]! * bary.z,
      );
    };
    mix(soup.normal, n).normalize();
    if (n.dot(view) > 0) n.negate();
    const albedo = mix(soup.color, away).toArray() as [number, number, number];
    const kind = KINDS[soup.kind[id]!]!;
    const lamp = soup.light[id]!;
    const own = emitted(id);
    p.copy(hit);
    const haze = 1 - Math.exp(-Math.max(0, distance - 16) / (distance > 500 ? 3300 : 330));
    const air = [AIR[0], AIR[1], AIR[2]] as const;
    const out: Sample = { color: [0, 0, 0], shine: [0, 0, 0], lamp: 0, phase: 0 };
    if (own[0] + own[1] + own[2] > 0) {
      const phase = noise(Math.round(p.x * 8) * 7.31 + Math.round(p.y * 8) * 3.7, Math.round(p.z * 8) * 5.17);
      for (let c = 0; c < 3; c++) {
        out.shine[c] = own[c]! * (1 - haze * 0.45);
        out.color[c] = out.shine[c]! + air[c]! * haze * 0.5 + albedo[c]! * 0.1;
      }
      out.lamp = lamp;
      out.phase = phase;
      return out;
    }

    const snowy = kind === "snow" || kind === "ground";
    if (kind === "ground") {
      const marks = tread(p.x, p.z);
      for (let c = 0; c < 3; c++) albedo[c]! *= marks[c]!;
      // Soft wind drifts.
      const k = distance < 90 ? 1 : 0;
      n.x += (noise(p.x * 0.9, p.z * 2.3) - noise(p.x * 0.9 + 0.4, p.z * 2.3)) * 0.55 * k;
      n.z += (noise(p.x * 0.9, p.z * 2.3) - noise(p.x * 0.9, p.z * 2.3 + 0.6)) * 0.4 * k;
      n.normalize();
    }
    if (kind === "rock") {
      // Snow stays wherever the mountain is not too steep.
      const load = Math.min(1, Math.max(0, (n.y - 0.62 + (noise(p.x / 14, p.y / 9) - 0.5) * 0.3) * 5));
      albedo[0] += (0.72 - albedo[0]) * load;
      albedo[1] += (0.78 - albedo[1]) * load;
      albedo[2] += (0.92 - albedo[2]) * load;
    }
    start.copy(p).addScaledVector(n, 0.012 + distance * 0.0002);
    const light: [number, number, number] = [0.013, 0.014, 0.036];

    // The two moonlights, each with a slightly soft edge to its shadow.
    for (const [from, color, wrap] of [[KEY, KEY_COLOR, snowy ? 0.2 : 0], [MOON, MOON_COLOR, 0]] as const) {
      const facing = (n.dot(from) + wrap) / (1 + wrap);
      if (facing <= 0) continue;
      toward.copy(from).addScaledVector(tangent.set(random() - 0.5, random() - 0.5, random() - 0.5), 0.05).normalize();
      if (!clear(start, toward, 600)) continue;
      for (let c = 0; c < 3; c++) light[c]! += color[c]! * facing;
    }

    // One look around for the sky's blue, or what the neighbours throw back.
    tangent.set(Math.abs(n.y) > 0.9 ? 1 : 0, Math.abs(n.y) > 0.9 ? 0 : 1, 0).cross(n).normalize();
    bitangent.crossVectors(n, tangent);
    const u = random();
    const a = random() * Math.PI * 2;
    toward.copy(n).multiplyScalar(Math.sqrt(1 - u)).addScaledVector(tangent, Math.cos(a) * Math.sqrt(u)).addScaledVector(bitangent, Math.sin(a) * Math.sqrt(u)).normalize();
    ray.origin.copy(start);
    ray.direction.copy(toward);
    const bounce = all.raycastFirst(ray, DoubleSide);
    const seen: [number, number, number] = !bounce || bounce.distance > 30
      ? sky(toward.y + 0.15)
      : [0.04 + soup.emit[bounce.faceIndex! * 3]! * 0.12, 0.05 + soup.emit[bounce.faceIndex! * 3 + 1]! * 0.12, 0.11 + soup.emit[bounce.faceIndex! * 3 + 2]! * 0.12];
    for (let c = 0; c < 3; c++) light[c]! += seen[c]! * 0.82;

    if (snowy) {
      const dim = kind === "ground" ? OPEN_SNOW : ROOF_SNOW;
      for (let c = 0; c < 3; c++) light[c]! *= dim[c]!;
    }

    // Windows, lanterns and fires nearby.
    for (const index of grid.get(`${Math.floor(p.x / CELL)},${Math.floor(p.z / CELL)}`) ?? []) {
      const glow = soup.glows[index]!;
      toward.fromArray(glow.position).sub(p);
      const d = toward.length();
      if (d > glow.radius) continue;
      toward.divideScalar(d);
      let facing = (n.dot(toward) + (snowy ? 0.25 : 0.05)) / 1.15;
      if (facing <= 0) continue;
      const [fx, fy, fz] = glow.facing;
      if (fx || fy || fz) facing *= Math.min(1, Math.max(0, -(toward.x * fx + toward.y * fy + toward.z * fz) * 1.6 + 0.25));
      const power = (glow.power * 1.5 * facing * (1 - (d / glow.radius) ** 2) ** 2) / (d * d + 0.55);
      if (power < 0.006) continue;
      toward.fromArray(glow.position).add(bitangent.set(random() - 0.5, random() - 0.5, random() - 0.5).multiplyScalar(0.22)).sub(start);
      const reach = toward.length();
      if (!clear(start, toward.divideScalar(reach), reach - 0.22)) continue;
      for (let c = 0; c < 3; c++) light[c]! += glow.color[c]! * power;
    }

    for (let c = 0; c < 3; c++) out.color[c] = albedo[c]! * light[c]!;
    if (kind === "ice" || kind === "water") {
      toward.copy(view).addScaledVector(n, -2 * view.dot(n));
      const rough = kind === "ice" ? 0.05 : 0.12;
      toward.x += (random() - 0.5) * rough;
      toward.y = Math.abs(toward.y + (random() - 0.5) * rough);
      const reflected = glimpse(start, toward.normalize());
      const share = kind === "ice" ? 0.45 : 0.28;
      for (let c = 0; c < 3; c++) out.color[c] = out.color[c]! * 0.8 + reflected[c]! * share;
    }
    // A few crystals catch the moon.
    if (snowy && distance < 70 && noise(p.x * 41, p.z * 41 + p.y * 17) > 0.93 && random() < 0.5) {
      out.color[0] += 0.09;
      out.color[1] += 0.11;
      out.color[2] += 0.17;
    }
    for (let c = 0; c < 3; c++) out.color[c] = out.color[c]! * (1 - haze) + air[c]! * haze;
    return out;
  }

  /** The slopes seen from beneath, through a nearer hill that another layer holds. */
  const underside = (id: number, view: Vector3): boolean =>
    KINDS[soup.kind[id]!] === "ground" && soup.normal[id * 9]! * view.x + soup.normal[id * 9 + 1]! * view.y + soup.normal[id * 9 + 2]! * view.z > 0.02;

  return { layer, shade, underside };
}
