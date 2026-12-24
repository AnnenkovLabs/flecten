import { Box3, Matrix4, type Mesh, type Object3D, Ray, Vector3 } from "three";
import type { Touchable } from "../contracts";

export interface Item extends Touchable {
  /** Bounds of the whole object in its own space, and what they were measured from. */
  box: Box3;
  shape: unknown;
  /** `object.matrixWorld` inverted, fresh since `place`. */
  inverse: Matrix4;
  /** Its buttons; the whole object when it has none of its own. */
  list: readonly Box3[];
}

/** One button of one item. */
export interface Spot {
  item: Item | undefined;
  index: number;
}

/** A button no deeper than this has a front, its +z side. */
export const FLAT = 0.02;

/** Bounds of the object in its own space, so a tilted sheet stays thin. */
function bounds(object: Object3D): Box3 {
  object.updateWorldMatrix(true, true);
  const into = object.matrixWorld.clone().invert();
  const box = new Box3();
  object.traverse((part) => {
    const { geometry } = part as Mesh;
    if (!geometry) return;
    geometry.computeBoundingBox();
    box.union(geometry.boundingBox!.clone().applyMatrix4(into.clone().multiply(part.matrixWorld)));
  });
  return box;
}

export const createItem = (touchable: Touchable): Item => ({
  ...touchable,
  box: bounds(touchable.object),
  shape: (touchable.object as Mesh).geometry,
  inverse: new Matrix4(),
  list: [],
});

export const shown = (object: Object3D): boolean => {
  for (let one: Object3D | null = object; one; one = one.parent) if (!one.visible) return false;
  return true;
};

export const inside = (object: Object3D, root: Object3D): boolean => {
  for (let one: Object3D | null = object; one; one = one.parent) if (one === root) return true;
  return false;
};

/** Once a frame before it is aimed at or poked. */
export function place(item: Item): void {
  const shape = (item.object as Mesh).geometry;
  if (shape !== item.shape) {
    item.shape = shape;
    item.box = bounds(item.object);
  }
  item.list = item.spots?.() ?? (item.box.isEmpty() ? [] : [item.box]);
  item.inverse.copy(item.object.matrixWorld).invert();
}

const local = new Vector3();
const ray = new Ray();

/** Metres along the world ray to the box of an item, or Infinity; `into` gets the point. */
export function rayBox(item: Item, box: Box3, world: Ray, into: Vector3): number {
  ray.copy(world).applyMatrix4(item.inverse);
  if (!ray.intersectBox(box, into)) return Infinity;
  return into.applyMatrix4(item.object.matrixWorld).distanceTo(world.origin);
}

/** The point of a box nearest to the world ray, a little inside its edges. */
export function nearest(item: Item, box: Box3, world: Ray, into: Vector3): Vector3 {
  ray.copy(world).applyMatrix4(item.inverse);
  box.getCenter(local);
  const edge = Math.min(0.003, (box.max.x - box.min.x) / 4, (box.max.y - box.min.y) / 4);
  for (let i = 0; i < 3; i++) {
    ray.closestPointToPoint(local, into);
    local.set(
      Math.min(box.max.x - edge, Math.max(box.min.x + edge, into.x)),
      Math.min(box.max.y - edge, Math.max(box.min.y + edge, into.y)),
      // Flat ones are pressed on their front.
      box.max.z - box.min.z > FLAT ? Math.min(box.max.z, Math.max(box.min.z, into.z)) : box.max.z,
    );
  }
  return into.copy(local).applyMatrix4(item.object.matrixWorld);
}
