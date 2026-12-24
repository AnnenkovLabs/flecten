import { BufferAttribute, type BufferGeometry, type Color } from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";

/** One part of a soft toy: non-indexed, with its own flat colour. */
export function part(source: BufferGeometry, tone: Color, shade = 1): BufferGeometry {
  const geometry = source.index ? source.toNonIndexed() : source;
  const count = geometry.getAttribute("position").count;
  const color = new Float32Array(count * 3);
  for (let i = 0; i < count; i++)
    color.set([tone.r * shade, tone.g * shade, tone.b * shade], i * 3);
  geometry.setAttribute("color", new BufferAttribute(color, 3));
  return geometry;
}

export const join = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
