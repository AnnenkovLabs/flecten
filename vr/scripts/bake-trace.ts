/** Light arriving at points: direct from the emitters, four diffuse bounces, contact occlusion, and which way most of it comes. */
import { type Box3, BufferAttribute, BufferGeometry, DoubleSide, Ray, Vector3 } from "three";
import { MeshBVH } from "three-mesh-bvh";
import { type PlaceName, PLACES } from "../src/places/statics";
import { createEmitters, createPointEmitters, halton, LAYERS } from "./bake-lights";

export interface Job { place: PlaceName; ids: Uint32Array; position: Float32Array; normal: Float32Array; away: boolean; jitter: boolean }
/** Per point: direct A, indirect A, direct B, indirect B, contact, dominant direction. */
export const STRIDE = 16;
/** First bounces; every second path goes on to a second, every fourth to a third, every eighth to a fourth. `BAKE_PATHS=8` gives a grainy preview. */
const PATHS = Number(process.env.BAKE_PATHS ?? 72);
const DEPTH = 4;
/** A lift where a surface is open to the room, so corners keep their shape without going black. */
const AMBIENT = [0.062, 0.052, 0.066] as const;

function occluders(place: PlaceName, away: boolean): { bvh: MeshBVH; index: Uint32Array; albedo: Float32Array } {
  const positions: number[] = [];
  const albedo: number[] = [];
  const index: number[] = [];
  for (const { geometry, group, loose } of PLACES[place].build().statics) {
    // What moves or hides at runtime throws no baked shadow.
    if (loose || (away && group !== "room")) continue;
    const base = positions.length / 3;
    for (const v of geometry.getAttribute("position").array) positions.push(v);
    for (const v of geometry.getAttribute("color").array) albedo.push(v);
    for (const i of geometry.getIndex()!.array) index.push(base + i);
  }
  const merged = new BufferGeometry();
  merged.setAttribute("position", new BufferAttribute(new Float32Array(positions), 3));
  const indices = new Uint32Array(index);
  merged.setIndex(new BufferAttribute(indices, 1));
  // The tree reorders `indices` in place, so a hit's face still points at its own vertices.
  return { bvh: new MeshBVH(merged), index: indices, albedo: new Float32Array(albedo) };
}

const trees: Partial<Record<string, ReturnType<typeof occluders>>> = {};

export function trace(job: Job): Float32Array {
  const { bvh, index, albedo } = (trees[`${job.place}/${job.away}`] ??= occluders(job.place, job.away));
  const ray = new Ray();
  const met = new Vector3();
  let within = 0;
  // Any hit will do for a shadow, so stop at the first one found.
  const blocker = {
    intersectsBounds: (box: Box3): boolean => ray.intersectBox(box, met) !== null && (box.containsPoint(ray.origin) || met.distanceToSquared(ray.origin) < within),
    intersectsTriangle: (triangle: { a: Vector3; b: Vector3; c: Vector3 }): boolean =>
      ray.intersectTriangle(triangle.a, triangle.b, triangle.c, false, met) !== null && met.distanceToSquared(ray.origin) < within,
  };
  const clear = (from: Vector3, direction: Vector3, distance: number): boolean => {
    ray.origin.copy(from);
    ray.direction.copy(direction);
    within = Math.max(0, distance - 0.012) ** 2;
    return !bvh.shapecast(blocker);
  };
  const lights = PLACES[job.place].lights;
  const emitters = lights ? createPointEmitters(clear, lights) : createEmitters(clear);

  const tangent = new Vector3();
  const bitangent = new Vector3();
  const direction = new Vector3();
  const hitPoint = new Vector3();
  const hitNormal = new Vector3();
  const tone = [0, 0, 0];
  let reach = 0;
  const bounce = (p: Vector3, n: Vector3, u: number, v: number): boolean => {
    tangent.set(Math.abs(n.y) > 0.9 ? 1 : 0, Math.abs(n.y) > 0.9 ? 0 : 1, 0).cross(n).normalize();
    bitangent.crossVectors(n, tangent);
    const r = Math.sqrt(u);
    const a = v * Math.PI * 2;
    direction.copy(n).multiplyScalar(Math.sqrt(1 - u)).addScaledVector(tangent, Math.cos(a) * r).addScaledVector(bitangent, Math.sin(a) * r);
    ray.origin.copy(p);
    ray.direction.copy(direction);
    const hit = bvh.raycastFirst(ray, DoubleSide);
    reach = hit ? hit.distance : Infinity;
    if (!hit) return false;
    hitNormal.copy(hit.face!.normal);
    if (hitNormal.dot(direction) > 0) hitNormal.negate();
    hitPoint.copy(hit.point).addScaledVector(hitNormal, 0.003);
    const vertex = index[hit.faceIndex! * 3]!;
    for (let c = 0; c < 3; c++) tone[c] = albedo[vertex * 3 + c]!;
    return true;
  };

  const count = job.position.length / 3;
  const out = new Float32Array(count * STRIDE);
  const p = new Vector3();
  const n = new Vector3();
  const q = new Vector3();
  const qn = new Vector3();
  const lean = new Vector3();
  const first = new Vector3();
  const sample = new Float32Array(LAYERS * 3);
  const through = [0, 0, 0];
  const brightness = (r: number, g: number, b: number): number => 0.2126 * r + 0.7152 * g + 0.0722 * b;
  for (let s = 0; s < count; s++) {
    n.fromArray(job.normal, s * 3).normalize();
    p.fromArray(job.position, s * 3).addScaledVector(n, 0.004);
    // Neighbouring texels turn their sample sets differently; the denoiser averages the grain away.
    const spin = job.jitter ? halton(job.ids[s]!, 5) : 0;
    const slide = job.jitter ? halton(job.ids[s]!, 7) : 0;
    lean.set(0, 0, 0);
    emitters.all(p, n, spin, slide, sample, lean);
    const o = s * STRIDE;
    let total = 0;
    for (let layer = 0; layer < LAYERS; layer++) {
      for (let c = 0; c < 3; c++) out[o + layer * 6 + c] = sample[layer * 3 + c]!;
      total += brightness(sample[layer * 3]!, sample[layer * 3 + 1]!, sample[layer * 3 + 2]!);
    }
    let near = 0;
    for (let i = 0; i < PATHS; i++) {
      const hit = bounce(p, n, (halton(i, 2) + slide) % 1, (halton(i, 3) + spin) % 1);
      if (reach < 0.11) near += 1 - reach / 0.11;
      const open = Math.min(1, Math.max(0, (reach - 0.05) / 0.7));
      for (let c = 0; c < 3; c++) out[o + 3 + c]! += (AMBIENT[c]! * open) / PATHS;
      if (!hit) continue;
      first.copy(direction);
      through[0] = through[1] = through[2] = 1;
      for (let depth = 1; ; depth++) {
        for (let c = 0; c < 3; c++) through[c]! *= tone[c]!;
        q.copy(hitPoint);
        qn.copy(hitNormal);
        emitters.one(q, qn, i * depth + Math.floor(spin * 97) + depth * 11, sample);
        // A path that stands for several carries their weight.
        const weight = (1 << (depth - 1)) / PATHS;
        for (let layer = 0; layer < LAYERS; layer++) {
          const r = through[0]! * sample[layer * 3]! * weight;
          const g = through[1]! * sample[layer * 3 + 1]! * weight;
          const b = through[2]! * sample[layer * 3 + 2]! * weight;
          out[o + layer * 6 + 3]! += r;
          out[o + layer * 6 + 4]! += g;
          out[o + layer * 6 + 5]! += b;
          const lit = brightness(r, g, b);
          total += lit;
          lean.addScaledVector(first, lit);
        }
        if (depth === DEPTH || i % (1 << depth) !== 0) break;
        if (!bounce(q, qn, (halton(i, 2 * depth + 1) + spin) % 1, (halton(i, 2 * depth + 3) + slide) % 1)) break;
      }
    }
    out[o + 12] = 1 - 0.55 * Math.min(1, (near / PATHS) * 2.2);
    if (total > 1e-5) lean.divideScalar(total);
    out.set([lean.x, lean.y, lean.z], o + 13);
  }
  return out;
}
