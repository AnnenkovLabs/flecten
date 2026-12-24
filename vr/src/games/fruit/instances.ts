// A pool of quads drawn in one call: the named per-instance attributes and the quad they share.
import {
  BufferAttribute,
  DynamicDrawUsage,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
} from "three";

export function quads<Name extends string>(
  count: number,
  sizes: Record<Name, number>,
): { geometry: InstancedBufferGeometry; data: Record<Name, InstancedBufferAttribute> } {
  const geometry = new InstancedBufferGeometry();
  geometry.setAttribute(
    "position",
    new BufferAttribute(new Float32Array([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0]), 3),
  );
  geometry.setIndex([0, 1, 2, 0, 2, 3]);
  const data = {} as Record<Name, InstancedBufferAttribute>;
  for (const name of Object.keys(sizes) as Name[]) {
    const attribute = new InstancedBufferAttribute(
      new Float32Array(count * sizes[name]),
      sizes[name],
    );
    geometry.setAttribute(name, attribute.setUsage(DynamicDrawUsage));
    data[name] = attribute;
  }
  geometry.instanceCount = 0;
  return { geometry, data };
}
