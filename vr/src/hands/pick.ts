import { type Intersection, type Ray, Raycaster, Vector3 } from "three";
import { type Item, nearest, rayBox, type Spot } from "./items";

/** Degrees within which a laser is drawn to a button. */
const SNAP = 2.5;
/** A button that has the aim keeps it until another is this much nearer to the ray, degrees. */
const STICK = 0.5;
/** Nothing is pulled towards a button that stands this far behind the board in the way, metres. */
const BEHIND = 0.03;

export interface Pick extends Spot {
  /** Where the laser ends and what a press hits. */
  at: Vector3;
  distance: number;
  /** Metres to the first thing in the way, button or not. */
  wall: number;
}

/** What a ray points at: the button it crosses, or else the button nearest to it. */
export function createPicker() {
  const raycaster = new Raycaster();
  raycaster.far = 4;
  const hits: Intersection[] = [];
  const point = new Vector3();
  const toward = new Vector3();
  const best = new Vector3();
  const kept = new Vector3();

  return function pick(ray: Ray, items: readonly Item[], into: Pick): void {
    const was = into.item;
    const index = into.index;
    into.item = undefined;
    into.index = -1;
    raycaster.ray.copy(ray);

    let wall = raycaster.far;
    let hit = Infinity;
    for (const item of items) {
      if (item.ground) continue;
      if (item.cast) {
        const d = item.cast(raycaster) ?? Infinity;
        if (d < hit) {
          hit = d;
          into.item = item;
          into.index = -1;
          into.at.copy(ray.origin).addScaledVector(ray.direction, d);
        }
        continue;
      }
      if (!item.spots) {
        // A thing without buttons is touched where it really is, not on its bounds.
        hits.length = 0;
        const first = raycaster.intersectObject(item.object, true, hits)[0];
        if (first && first.distance < hit) {
          hit = first.distance;
          into.item = item;
          into.index = 0;
          into.at.copy(first.point);
        }
        continue;
      }
      if (!item.box.isEmpty()) wall = Math.min(wall, rayBox(item, item.box, ray, point));
      for (let i = 0; i < item.list.length; i++) {
        const d = rayBox(item, item.list[i]!, ray, point);
        if (d >= hit) continue;
        hit = d;
        into.item = item;
        into.index = i;
        into.at.copy(point);
      }
    }
    into.wall = Math.min(wall, hit);
    // Something nearer covers what was hit.
    if (hit > wall + BEHIND) into.item = undefined;
    if (into.item) {
      into.distance = hit;
      return;
    }

    let angle = Infinity;
    let own = Infinity;
    for (const item of items) {
      if (item.cast) continue;
      const snap = item.snap ?? SNAP;
      for (let i = 0; i < item.list.length; i++) {
        nearest(item, item.list[i]!, ray, point);
        toward.copy(point).sub(ray.origin);
        const d = toward.length();
        const off = (toward.angleTo(ray.direction) * 180) / Math.PI;
        if (d > wall + BEHIND || d > raycaster.far) continue;
        const mine = item === was && i === index;
        if (mine && off < snap * 1.4) {
          own = off;
          kept.copy(point);
        }
        if (off < snap && off < angle) {
          angle = off;
          into.item = item;
          into.index = i;
          best.copy(point);
        }
      }
    }
    if (own < angle + STICK) {
      into.item = was;
      into.index = index;
      best.copy(kept);
    }
    if (!into.item) {
      under(ray, items, wall, into);
      return;
    }
    into.at.copy(best);
    into.distance = best.distanceTo(ray.origin);
  };

  /** Nothing took the laser: it may lie on the floor. */
  function under(ray: Ray, items: readonly Item[], wall: number, into: Pick): void {
    const reach = raycaster.far;
    raycaster.far = wall + BEHIND;
    for (const item of items) {
      const d = item.ground ? item.cast?.(raycaster) : undefined;
      if (d === undefined) continue;
      into.item = item;
      into.distance = d;
      into.at.copy(ray.origin).addScaledVector(ray.direction, d);
    }
    raycaster.far = reach;
  }
}
