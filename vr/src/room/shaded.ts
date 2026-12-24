import { BufferAttribute, type BufferGeometry, Color, Vector3 } from "three";

const KEY = new Vector3(0.45, 0.75, 0.5).normalize();

/** Colour with the shading already in it, so the little things need no lights. */
export function shaded(
  geometry: BufferGeometry,
  hex: number,
  glow = false,
  smooth = false,
): BufferGeometry {
  const plain = geometry.index ? geometry.toNonIndexed() : geometry;
  // Recomputed on loose triangles, the normals come out faceted; `smooth` keeps the round ones.
  if (!glow && !smooth) plain.computeVertexNormals();
  plain.deleteAttribute("uv");
  const normal = plain.getAttribute("normal");
  const tone = new Color(hex);
  const data = new Float32Array(normal.count * 3);
  const n = new Vector3();
  for (let i = 0; i < normal.count; i++) {
    const light = glow ? 1.6 : 0.45 + 0.75 * Math.max(0, n.fromBufferAttribute(normal, i).dot(KEY));
    data.set([tone.r * light, tone.g * light, tone.b * light], i * 3);
  }
  plain.setAttribute("color", new BufferAttribute(data, 3));
  return plain;
}
