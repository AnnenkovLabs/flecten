/** Books as one geometry. A cover shows its cell of the atlas; every other face is flat felt or paper. */
import { BufferAttribute, BufferGeometry, Color, Matrix4, Vector3 } from "three";
import { cellUv, WHITE } from "./covers";

const PAPER = new Color(0xd9c6a0);
/** The lamp is warm and stands above: covers are a little darker towards the foot. */
const TOP = new Color(0.98, 0.93, 0.86);
const FOOT = new Color(0.8, 0.73, 0.68);

/** Corners of each face as signs of the half sizes, counter clockwise seen from outside. */
const FACES = [
  // front
  [-1, -1, 1, 1, -1, 1, 1, 1, 1, -1, 1, 1],
  // back
  [1, -1, -1, -1, -1, -1, -1, 1, -1, 1, 1, -1],
  // spine, left
  [-1, -1, -1, -1, -1, 1, -1, 1, 1, -1, 1, -1],
  // fore edge, right
  [1, -1, 1, 1, -1, -1, 1, 1, -1, 1, 1, 1],
  // head
  [-1, 1, 1, 1, 1, 1, 1, 1, -1, -1, 1, -1],
  // tail
  [-1, -1, -1, 1, -1, -1, 1, -1, 1, -1, -1, 1],
] as const;
const VERTICES = FACES.length * 4;

const corner = new Vector3();
const colour = new Color();

const BINDING = new Color("#d9a566");

/** The blank book, bound: two boards and a spine that stand a little proud of its thick pages. */
export function createBlank(width: number, height: number, depth: number): BufferGeometry {
  const books = createBooks(4, width, height, depth);
  const board = 0.008 / depth;
  const part = (
    i: number,
    scale: [number, number, number],
    at: [number, number, number],
    front: number | Color,
  ): void => {
    const matrix = new Matrix4().makeScale(...scale).setPosition(...at);
    books.write(i, matrix, front, BINDING);
  };
  part(0, [1, 1, board], [0, 0, (depth - 0.008) / 2], 0);
  part(1, [1, 1, board], [0, 0, -(depth - 0.008) / 2], BINDING);
  part(2, [0.012 / width, 1, 1 - 2 * board], [-(width - 0.012) / 2, 0, 0], BINDING);
  part(3, [0.92, 0.95, 1 - 2 * board], [0.001, 0, 0], PAPER);
  books.commit();
  return books.geometry;
}

export interface Books {
  geometry: BufferGeometry;
  /**
   * Puts book `i` where `matrix` has it. The front shows atlas cell `front`, or is plain `front` colour.
   * `felt` colours back and spine.
   */
  write(i: number, matrix: Matrix4, front: number | Color, felt: Color): void;
  hide(i: number): void;
  /** Once after any writes and hides. */
  commit(): void;
}

export function createBooks(count: number, width: number, height: number, depth: number): Books {
  const geometry = new BufferGeometry();
  const position = new BufferAttribute(new Float32Array(count * VERTICES * 3), 3);
  const uv = new BufferAttribute(new Float32Array(count * VERTICES * 2), 2);
  const color = new BufferAttribute(new Float32Array(count * VERTICES * 3), 3);
  const index: number[] = [];
  for (let face = 0; face < count * FACES.length; face++) {
    const a = face * 4;
    index.push(a, a + 1, a + 2, a, a + 2, a + 3);
  }
  geometry.setAttribute("position", position);
  geometry.setAttribute("uv", uv);
  geometry.setAttribute("color", color);
  geometry.setIndex(index);

  return {
    geometry,
    write(i, matrix, front, felt) {
      const cell = typeof front === "number" ? cellUv(front) : undefined;
      FACES.forEach((face, f) => {
        for (let c = 0; c < 4; c++) {
          const at = i * VERTICES + f * 4 + c;
          const sx = face[c * 3]!;
          const sy = face[c * 3 + 1]!;
          corner
            .set((sx * width) / 2, (sy * height) / 2, (face[c * 3 + 2]! * depth) / 2)
            .applyMatrix4(matrix);
          position.setXYZ(at, corner.x, corner.y, corner.z);
          if (f === 0 && cell) uv.setXY(at, cell[sx < 0 ? 0 : 2], cell[sy < 0 ? 1 : 3]);
          else uv.setXY(at, WHITE[0], WHITE[1]);
          const light = sy > 0 ? TOP : FOOT;
          if (f === 0) colour.copy(cell ? light : (front as Color));
          else if (f === 1 || f === 2) colour.copy(felt).multiplyScalar(f === 1 ? 0.45 : 0.62);
          else colour.copy(PAPER).multiplyScalar(f === 3 ? 0.72 : f === 4 ? 0.85 : 0.4);
          if (f === 0 && !cell) colour.multiply(light);
          color.setXYZ(at, colour.r, colour.g, colour.b);
        }
      });
    },
    hide(i) {
      for (let v = 0; v < VERTICES; v++) position.setXYZ(i * VERTICES + v, 0, 0, 0);
    },
    commit() {
      position.needsUpdate = uv.needsUpdate = color.needsUpdate = true;
      geometry.computeBoundingSphere();
    },
  };
}
