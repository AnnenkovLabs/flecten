import {
  BufferAttribute,
  type BufferGeometry,
  CircleGeometry,
  Color,
  DoubleSide,
  Mesh,
  MeshBasicMaterial,
  Shape,
  ShapeGeometry,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";

function rounded(w: number, h: number, r: number): ShapeGeometry {
  const x = w / 2;
  const y = h / 2;
  const shape = new Shape();
  shape.moveTo(-x + r, -y);
  shape.lineTo(x - r, -y);
  shape.quadraticCurveTo(x, -y, x, -y + r);
  shape.lineTo(x, y - r);
  shape.quadraticCurveTo(x, y, x - r, y);
  shape.lineTo(-x + r, y);
  shape.quadraticCurveTo(-x, y, -x, y - r);
  shape.lineTo(-x, -y + r);
  shape.quadraticCurveTo(-x, -y, -x + r, -y);
  return new ShapeGeometry(shape, 4);
}

function inked(geometry: BufferGeometry, hex: number): BufferGeometry {
  const color = new Color(hex);
  const count = geometry.getAttribute("position").count;
  const data = new Float32Array(count * 3);
  for (let i = 0; i < count; i++) data.set([color.r, color.g, color.b], i * 3);
  geometry.setAttribute("color", new BufferAttribute(data, 3));
  return geometry;
}

/** A running stitch just inside a w by h tag. */
function stitches(w: number, h: number): BufferGeometry[] {
  const run = (
    from: number,
    to: number,
    place: (at: number) => ShapeGeometry,
  ): BufferGeometry[] => {
    const count = Math.max(2, Math.round((to - from) / 0.0125));
    return Array.from({ length: count }, (_, i) =>
      inked(place(from + ((i + 0.5) / count) * (to - from)), 0xe8a45c),
    );
  };
  return [-1, 1].flatMap((side) => [
    ...run(
      -w / 2,
      w / 2,
      (x) => rounded(0.007, 0.0024, 0.0011).translate(x, (side * h) / 2, 0.0008) as ShapeGeometry,
    ),
    ...run(
      -h / 2,
      h / 2,
      (y) => rounded(0.0024, 0.007, 0.0011).translate((side * w) / 2, y, 0.0008) as ShapeGeometry,
    ),
  ]);
}

/** The felt tag it holds up while waiting: an amber button and two sewn lines, nothing to read. */
export function createCard(): Mesh {
  const parts = [
    inked(rounded(0.132, 0.094, 0.015), 0x17131f).translate(0, 0, -0.0016),
    inked(rounded(0.125, 0.087, 0.012), 0x34283f),
    ...stitches(0.107, 0.069),
    inked(new CircleGeometry(0.0125, 20), 0xe8a45c).translate(-0.028, 0.008, 0.0008),
    inked(new CircleGeometry(0.0035, 10), 0x34283f).translate(-0.028, 0.008, 0.0012),
    inked(rounded(0.038, 0.0065, 0.0032), 0xf0e6d2).translate(0.016, 0.015, 0.0008),
    inked(rounded(0.038, 0.0065, 0.0032), 0xa99cb4).translate(0.016, -0.001, 0.0008),
    inked(rounded(0.072, 0.0065, 0.0032), 0xa99cb4).translate(0, -0.022, 0.0008),
  ];
  const mesh = new Mesh(
    mergeGeometries(parts)!,
    new MeshBasicMaterial({ vertexColors: true, side: DoubleSide }),
  );
  mesh.castShadow = true;
  mesh.visible = false;
  return mesh;
}
