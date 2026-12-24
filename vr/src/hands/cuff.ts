// The folded rib cuff with a turned hem, and the small dark end of the sleeve inside it; all ride the wrist.
import { BufferAttribute, BufferGeometry, Color } from "three";

const AROUND = 28;
/** Back along the forearm, half width, and which yarn: the cuff's or the sleeve's. */
const PROFILE: ReadonlyArray<readonly [number, number, 0 | 1]> = [
  [-0.009, 0.03, 0],
  [-0.011, 0.0345, 0],
  [-0.007, 0.0372, 0],
  [-0.001, 0.0377, 0],
  [0.003, 0.0348, 0],
  [0.008, 0.0353, 0],
  [0.027, 0.0352, 0],
  [0.031, 0.0335, 0],
  [0.031, 0.028, 0],
  // The sleeve fills it: a small soft end in shadow, never a hole.
  [0.031, 0.027, 1],
  [0.037, 0.0245, 1],
  [0.042, 0.018, 1],
  [0.0445, 0.009, 1],
];
const END = 0.045;
/** The end of the arm is oval. */
const FLAT = 0.76;

export function cuffGeometry(cuff: number, sleeve: number): BufferGeometry {
  const yarn = [new Color(cuff), new Color(sleeve)];
  const rings = PROFILE.length;
  const count = rings * (AROUND + 1) + 1;
  const position = new Float32Array(count * 3);
  const color = new Float32Array(count * 3);
  const knit = new Float32Array(count * 4);
  const index: number[] = [];
  PROFILE.forEach(([z, radius, which], j) => {
    for (let i = 0; i <= AROUND; i++) {
      const a = (i / AROUND) * Math.PI * 2;
      const at = j * (AROUND + 1) + i;
      position.set([Math.cos(a) * radius, Math.sin(a) * radius * FLAT, z], at * 3);
      color.set([yarn[which]!.r, yarn[which]!.g, yarn[which]!.b], at * 3);
      // -1 marks the rib.
      knit.set([Math.cos(a), Math.sin(a), z, which === 0 ? -1 : 0], at * 4);
      if (j === 0 || i === AROUND) continue;
      const below = at - AROUND - 1;
      index.push(below, below + 1, at, below + 1, at + 1, at);
    }
  });
  const middle = count - 1;
  position.set([0, 0, END], middle * 3);
  color.set([yarn[1]!.r, yarn[1]!.g, yarn[1]!.b], middle * 3);
  for (let i = 0; i < AROUND; i++) {
    const last = (rings - 1) * (AROUND + 1) + i;
    index.push(last, last + 1, middle);
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(position, 3));
  geometry.setAttribute("color", new BufferAttribute(color, 3));
  geometry.setAttribute("knit", new BufferAttribute(knit, 4));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  // The first and last column share a place but not a vertex: give them one normal.
  const normal = geometry.getAttribute("normal");
  for (let j = 0; j < rings; j++) {
    const a = j * (AROUND + 1),
      b = a + AROUND;
    const x = normal.getX(a) + normal.getX(b),
      y = normal.getY(a) + normal.getY(b),
      z = normal.getZ(a) + normal.getZ(b);
    const length = Math.hypot(x, y, z) || 1;
    normal.setXYZ(a, x / length, y / length, z / length);
    normal.setXYZ(b, x / length, y / length, z / length);
  }
  geometry.setAttribute("skinIndex", new BufferAttribute(new Uint16Array(count * 4), 4));
  const weight = new Float32Array(count * 4);
  for (let i = 0; i < count; i++) weight[i * 4] = 1;
  geometry.setAttribute("skinWeight", new BufferAttribute(weight, 4));
  return geometry;
}
