// The veranda of this round: a curved wall of honey planks to splash, its floor, the snowy ledge the fruit
// flies up from behind, and two paper lanterns.
import {
  BufferAttribute,
  BufferGeometry,
  Group,
  LatheGeometry,
  Mesh,
  Vector2,
  type Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { MOUND } from "../arena/land";
import { seeded } from "../random";
import { START } from "./field";
import { LIGHT } from "./light";
import { halos, LAMPS, lanterns, PLANKS, surface, TOP, WALL } from "./stage-look";

/** The wall reaches this many radians to each side of straight ahead. */
const WIDE = (76 * Math.PI) / 180;
/** Behind the person the boards reach this far; in front of them, to the wall. */
const BACK = 1.78;
/** The boards lie just over zero, so that no ground at that height shows through them. */
const BOARDS = 0.006;
export type Surface = "wall" | "floor" | "lantern";

/** Height of the snow bank at `r` metres from the middle. */
const bank = (r: number): number => 0.13 * Math.max(0, 1 - ((r - START) / 0.12) ** 2);

export interface Stage {
  object: Group;
  place(spot: Vector3): void;
  /** Whether a drop at `at` has landed; puts it on the surface and writes which way the surface faces. */
  hit(at: Vector3, normal: Vector3): Surface | undefined;
}

/** A sheet swept round the person through `profile` points of [radius, height, u, v, kind]. */
function swept(
  wide: number,
  steps: number,
  profile: (angle: number, i: number) => readonly [number, number],
  rows: number,
  uv: (angle: number, r: number, y: number) => readonly [number, number],
  kind: number,
): BufferGeometry {
  const position: number[] = [];
  const uvs: number[] = [];
  const surface: number[] = [];
  const index: number[] = [];
  for (let s = 0; s <= steps; s++) {
    const angle = (s / steps) * 2 * wide - wide;
    for (let i = 0; i < rows; i++) {
      const [r, y] = profile(angle, i);
      position.push(Math.sin(angle) * r, y, -Math.cos(angle) * r);
      uvs.push(...uv(angle, r, y));
      surface.push(kind);
    }
    if (s === steps) continue;
    for (let i = 0; i < rows - 1; i++) {
      const a = s * rows + i;
      index.push(a, a + rows, a + 1, a + 1, a + rows, a + rows + 1);
    }
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("uv", new BufferAttribute(new Float32Array(uvs), 2));
  geometry.setAttribute("surface", new BufferAttribute(new Float32Array(surface), 1));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  return geometry;
}

function woodAndSnow(): BufferGeometry {
  const random = seeded(8);
  const lumps = Array.from({ length: 65 }, () => 0.8 + random() * 0.45);
  const wall = swept(
    WIDE,
    64,
    (_, i) => [WALL, i ? TOP : -0.05],
    2,
    (angle, _, y) => [(angle * WALL) / PLANKS, y / PLANKS],
    0,
  );
  // Boards under the feet: all round the person, and out to the wall in front.
  const boards = (angle: number, r: number): readonly [number, number] => [
    (Math.cos(angle) * r) / PLANKS,
    (Math.sin(angle) * r) / PLANKS,
  ];
  const floor = swept(WIDE, 48, (_, i) => [i ? BACK : WALL, BOARDS], 2, boards, 1);
  const under = swept(Math.PI, 64, (_, i) => [i ? 0 : BACK, BOARDS], 2, boards, 1);
  const step = (angle: number, wide: number): number =>
    Math.round(((angle + wide) / (2 * wide)) * 64);
  const lip = [-0.12, -0.105, -0.06, 0, 0.06, 0.105, 0.12];
  const ledge = swept(
    WIDE + 0.08,
    64,
    (angle, i) => {
      // Drifted, not laid: it swells and thins along its length and dies away at the ends.
      const swell =
        (1 + 0.4 * Math.sin(angle * 6.3 + 1) + 0.22 * Math.sin(angle * 15.7)) *
        Math.min(1, (WIDE + 0.08 - Math.abs(angle)) * 4);
      const high = bank(START + lip[i]!) * lumps[step(angle, WIDE + 0.08)]!;
      return [START + lip[i]! * swell, i === 0 || i === 6 ? -0.12 : high * Math.min(1.2, swell)];
    },
    7,
    () => [0, 0],
    2,
  );
  const cap = swept(
    WIDE,
    64,
    (angle, i) => {
      const high = 0.07 * lumps[step(angle, WIDE)]!;
      return [
        [WALL, TOP - 0.035],
        [WALL - 0.07, TOP],
        [WALL - 0.05, TOP + high],
        [WALL + 0.08, TOP + high * 0.6],
      ][i] as [number, number];
    },
    4,
    () => [0, 0],
    2,
  );
  // A wooden stool at the back for the teammate to stand on.
  const high = MOUND.y - 0.008;
  const stool = new LatheGeometry(
    [
      [0.2, 0],
      [0.23, high * 0.3],
      [0.22, high * 0.75],
      [0.25, high - 0.035],
      [0.25, high],
      [0, high],
    ].map(([r, y]) => new Vector2(r, y)),
    24,
  );
  stool.setAttribute(
    "surface",
    new BufferAttribute(new Float32Array(stool.getAttribute("position").count), 1),
  );
  stool.translate(MOUND.x, 0, MOUND.z);
  return mergeGeometries([wall, floor, under, ledge, cap, stool])!;
}

export function createStage(): Stage {
  const object = new Group();
  object.add(new Mesh(woodAndSnow(), surface()), lanterns(), halos());
  for (const mesh of object.children) mesh.frustumCulled = false;
  object.visible = false;

  return {
    object,
    place(spot) {
      object.position.set(spot.x, 0, spot.z);
      LIGHT.lampA.value.copy(LAMPS[0]!).add(object.position);
      LIGHT.lampB.value.copy(LAMPS[1]!).add(object.position);
    },
    hit(at, normal) {
      const x = at.x - object.position.x;
      const z = at.z - object.position.z;
      const r = Math.hypot(x, z);
      const front = Math.abs(Math.atan2(x, -z)) < WIDE;
      // The paper lanterns catch drops too.
      for (const lamp of LAMPS) {
        const dx = (x - lamp.x) / 0.17;
        const dy = (at.y - lamp.y) / 0.215;
        const dz = (z - lamp.z) / 0.17;
        const inside = Math.hypot(dx, dy, dz);
        if (inside > 1.08 || inside < 0.3) continue;
        normal.set(dx / 0.17, dy / 0.215, dz / 0.17).normalize();
        at.set(
          object.position.x + lamp.x + (dx / inside) * 0.17,
          lamp.y + (dy / inside) * 0.215,
          object.position.z + lamp.z + (dz / inside) * 0.17,
        );
        return "lantern";
      }
      if (front && r >= WALL - 0.02 && at.y < TOP && at.y > -0.05) {
        normal.set(-x / r, 0, -z / r);
        at.x = object.position.x + (x * WALL) / r;
        at.z = object.position.z + (z * WALL) / r;
        return "wall";
      }
      if (r > (front ? WALL : BACK)) return;
      const level = front && Math.abs(r - START) < 0.11 ? Math.max(BOARDS, bank(r)) : BOARDS;
      if (at.y > level || at.y < level - 0.2) return;
      at.y = level;
      normal.set(0, 1, 0);
      return "floor";
    },
  };
}
