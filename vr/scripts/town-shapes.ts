/** Small shape helpers for the village: matrices, boxes, rods, soft snow. */
import { BoxGeometry, BufferGeometry, CylinderGeometry, Euler, Float32BufferAttribute, IcosahedronGeometry, Matrix4, Quaternion, Vector3 } from "three";
import { seeded } from "../src/room/geometry";
import type { Look, Soup } from "./town-soup";

export const v = (x: number, y: number, z: number): Vector3 => new Vector3(x, y, z);

export function place(x: number, y: number, z: number, yaw = 0, pitch = 0, roll = 0, sx = 1, sy = 1, sz = 1): Matrix4 {
  return new Matrix4().compose(v(x, y, z), new Quaternion().setFromEuler(new Euler(pitch, yaw, roll, "YXZ")), v(sx, sy, sz));
}

export const join = (parent: Matrix4, child: Matrix4): Matrix4 => new Matrix4().multiplyMatrices(parent, child);

export function box(soup: Soup, look: Look, at: Matrix4, w: number, h: number, d: number, x: number, y: number, z: number, yaw = 0, pitch = 0, roll = 0): void {
  soup.add(new BoxGeometry(w, h, d), look, join(at, place(x, y, z, yaw, pitch, roll)));
}

/** A round bar from one point to another, in the space of `at`. */
export function rod(soup: Soup, look: Look, at: Matrix4, from: Vector3, to: Vector3, radius: number, tip = radius, sides = 7): void {
  const along = to.clone().sub(from);
  const geometry = new CylinderGeometry(tip, radius, along.length(), sides, 1);
  const turn = new Quaternion().setFromUnitVectors(v(0, 1, 0), along.normalize());
  soup.add(geometry, look, join(at, new Matrix4().compose(from.clone().add(to).multiplyScalar(0.5), turn, v(1, 1, 1))));
}

/** A soft lump: a sphere pushed about, smooth shaded. */
export function lump(soup: Soup, look: Look, at: Matrix4, x: number, y: number, z: number, rx: number, ry: number, rz: number, seed = 1, rough = 0.12): void {
  const geometry = new IcosahedronGeometry(1, 2);
  const position = geometry.getAttribute("position");
  const normal = geometry.getAttribute("normal");
  const p = new Vector3();
  const random = seeded(seed);
  const [a, b, c] = [random() * 6, random() * 6, random() * 6];
  for (let i = 0; i < position.count; i++) {
    p.fromBufferAttribute(position, i);
    normal.setXYZ(i, p.x / rx, p.y / ry, p.z / rz);
    const swell = 1 + rough * (Math.sin(p.x * 3 + a) * Math.sin(p.y * 3 + b) + Math.sin(p.z * 4 + c) * 0.5);
    position.setXYZ(i, p.x * rx * swell, p.y * ry * swell, p.z * rz * swell);
  }
  soup.add(geometry, look, join(at, place(x, y, z)));
}

/** A grid surface; `at` gives the point for u and w from 0 to 1. Normals are smoothed. */
export function sheet(soup: Soup, look: Look, matrix: Matrix4, columns: number, rows: number, at: (u: number, w: number, out: Vector3) => void): void {
  const position: number[] = [];
  const index: number[] = [];
  const p = new Vector3();
  for (let j = 0; j <= rows; j++) {
    for (let i = 0; i <= columns; i++) {
      at(i / columns, j / rows, p);
      position.push(p.x, p.y, p.z);
    }
  }
  for (let j = 0; j < rows; j++) {
    for (let i = 0; i < columns; i++) {
      const a = j * (columns + 1) + i;
      index.push(a, a + columns + 1, a + 1, a + 1, a + columns + 1, a + columns + 2);
    }
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  soup.add(geometry, look, matrix);
}

/** A flat polygon given counter clockwise as seen from its front, as a fan. */
export function panel(soup: Soup, look: Look, at: Matrix4, points: Array<[number, number, number]>): void {
  const position: number[] = [];
  for (let i = 1; i < points.length - 1; i++) position.push(...points[0]!, ...points[i]!, ...points[i + 1]!);
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
  geometry.computeVertexNormals();
  soup.add(geometry, look, at);
}

export const SNOW: Look = { color: 0xe4eaf8, kind: "snow" };
