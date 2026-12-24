import { BufferGeometry, Float32BufferAttribute, Vector3 } from "three";
import type { Sdf } from "./sdf";

const EPS = 0.012;
export function gradient(f: Sdf, x: number, y: number, z: number, out: Vector3, e = EPS): Vector3 {
  return out
    .set(
      f(x + e, y, z) - f(x - e, y, z),
      f(x, y + e, z) - f(x, y - e, z),
      f(x, y, z + e) - f(x, y, z - e),
    )
    .normalize();
}

/** Surface nets over a box of body units, with SDF normals and a per-vertex occlusion term. */
/** `relief` is the step the normals are read over: a wide one rounds off the creases light would show. */
export function surfaceNets(f: Sdf, cell: number, relief = EPS): BufferGeometry {
  const min = [-1.4, -1.24, -1.3];
  const n = [
    Math.ceil(2.8 / cell) + 1,
    Math.ceil(2.48 / cell) + 1,
    Math.ceil(2.26 / cell) + 1,
  ] as const;
  const at = (i: number, j: number, k: number): number => i + n[0] * (j + n[1] * k);
  const values = new Float32Array(n[0] * n[1] * n[2]);
  for (let k = 0; k < n[2]; k++)
    for (let j = 0; j < n[1]; j++)
      for (let i = 0; i < n[0]; i++) {
        values[at(i, j, k)] = f(min[0]! + i * cell, min[1]! + j * cell, min[2]! + k * cell);
      }

  const vertexOf = new Int32Array(values.length).fill(-1);
  const positions: number[] = [];
  const normals: number[] = [];
  const occlusion: number[] = [];
  const normal = new Vector3();
  const corner = new Float32Array(8);
  for (let k = 0; k < n[2] - 1; k++)
    for (let j = 0; j < n[1] - 1; j++)
      for (let i = 0; i < n[0] - 1; i++) {
        let mask = 0;
        for (let c = 0; c < 8; c++) {
          corner[c] = values[at(i + (c & 1), j + ((c >> 1) & 1), k + (c >> 2))]!;
          if (corner[c]! < 0) mask |= 1 << c;
        }
        if (mask === 0 || mask === 255) continue;
        // The vertex is the mean of the crossings on the cell's twelve edges.
        const sum = [0, 0, 0];
        let count = 0;
        for (let c = 0; c < 8; c++)
          for (const bit of [1, 2, 4]) {
            if (c & bit) continue;
            const a = corner[c]!;
            const b = corner[c | bit]!;
            if (a < 0 === b < 0) continue;
            const t = a / (a - b);
            sum[0]! += (c & 1) + (bit === 1 ? t : 0);
            sum[1]! += ((c >> 1) & 1) + (bit === 2 ? t : 0);
            sum[2]! += (c >> 2) + (bit === 4 ? t : 0);
            count++;
          }
        let x = min[0]! + (i + sum[0]! / count) * cell;
        let y = min[1]! + (j + sum[1]! / count) * cell;
        let z = min[2]! + (k + sum[2]! / count) * cell;
        // One Newton step pulls the net vertex onto the true surface.
        const d = f(x, y, z);
        gradient(f, x, y, z, normal);
        x -= normal.x * d;
        y -= normal.y * d;
        z -= normal.z * d;
        gradient(f, x, y, z, normal, relief);
        let ao = 0;
        for (let s = 0; s < 3; s++) {
          const h = 0.05 + 0.11 * s;
          ao += (h - f(x + normal.x * h, y + normal.y * h, z + normal.z * h)) / (1 + s);
        }
        vertexOf[at(i, j, k)] = positions.length / 3;
        positions.push(x, y, z);
        normals.push(normal.x, normal.y, normal.z);
        occlusion.push(Math.max(0, Math.min(1, 1 - ao * 1.9)));
      }

  // One quad around every grid edge that crosses the surface.
  const index: number[] = [];
  const step = [1, n[0], n[0] * n[1]] as const;
  for (let k = 1; k < n[2] - 1; k++)
    for (let j = 1; j < n[1] - 1; j++)
      for (let i = 1; i < n[0] - 1; i++) {
        const here = at(i, j, k);
        for (let axis = 0; axis < 3; axis++) {
          const a = values[here]! < 0;
          if (a === values[here + step[axis]!]! < 0) continue;
          const u = step[(axis + 1) % 3]!;
          const v = step[(axis + 2) % 3]!;
          const q = [
            vertexOf[here - u - v]!,
            vertexOf[here - v]!,
            vertexOf[here]!,
            vertexOf[here - u]!,
          ];
          if (!a) q.reverse();
          index.push(q[0]!, q[1]!, q[2]!, q[0]!, q[2]!, q[3]!);
        }
      }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(positions, 3));
  geometry.setAttribute("normal", new Float32BufferAttribute(normals, 3));
  geometry.setAttribute("occlusion", new Float32BufferAttribute(occlusion, 1));
  geometry.setIndex(index);
  return geometry;
}
