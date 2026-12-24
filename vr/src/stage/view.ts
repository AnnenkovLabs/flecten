import * as THREE from "three";
import { createMeshes } from "./meshes";
import { createShadows, type Footprint } from "./shadows";
import { createSheets } from "./sheets";
import type { Update } from "./validate";

const MEDIA: readonly string[] = ["text", "code", "picture", "lift"];

/** One play's picture: meshes, sheets and their shadows. */
export function createView(pictures: Readonly<Record<string, string>>) {
  const root = new THREE.Group();
  const meshes = createMeshes();
  const sheets = createSheets(pictures);
  const shadows = createShadows();
  root.add(meshes.root, sheets.root, shadows.mesh);
  const box = new THREE.Box3();
  const part = new THREE.Box3();

  /** The box of everything under one top object, at full size. */
  const boxOf = (id: number): THREE.Box3 => {
    box.makeEmpty();
    for (const object of (meshes.tops.get(id)?.group.children ?? []) as THREE.Mesh[]) {
      if (!object.visible) continue;
      object.geometry.boundingBox ?? object.geometry.computeBoundingBox();
      if (object instanceof THREE.InstancedMesh) {
        object.boundingBox ?? object.computeBoundingBox();
        part.copy(object.boundingBox!);
      } else part.copy(object.geometry.boundingBox!);
      if (!part.isEmpty()) box.union(part.applyMatrix4(object.matrix));
    }
    return box;
  };

  /** Meshes follow the same rule as boards: an earlier step is off the table. */
  const showStep = () => {
    const last = new Map<number, number>();
    for (const { state } of meshes.all.values())
      last.set(state.top, Math.max(last.get(state.top) ?? 1, state.step));
    const current = Math.max(sheets.current, ...last.values());
    for (const [id, top] of meshes.tops) top.group.visible = (last.get(id) ?? 1) >= current;
  };

  const ground = () => {
    const list: Footprint[] = [];
    for (const [id, top] of meshes.tops) {
      if (!top.group.visible || boxOf(id).isEmpty()) continue;
      const w = (box.max.x - box.min.x) / 2;
      const d = (box.max.z - box.min.z) / 2;
      list.push({
        x: box.min.x + w,
        z: box.min.z + d,
        w: w + 0.012,
        d: d + 0.012,
        lift: box.min.y,
      });
    }
    for (const { surface, w, h, visible, kind } of sheets.all.values()) {
      if (!visible || kind === "lift") continue;
      const e = surface.object.matrix.elements;
      const scale = Math.hypot(e[0]!, e[1]!, e[2]!);
      if (scale < 0.01) continue;
      list.push({
        x: e[12]!,
        z: e[14]!,
        w: w * scale * 0.45,
        d: 0.026,
        lift: e[13]! - (h * scale) / 2,
      });
    }
    shadows.set(list);
  };

  return {
    root,
    meshes,
    sheets,
    boxOf,
    get empty() {
      return !meshes.all.size && !sheets.all.size;
    },
    /** Takes fonts and pictures for new sheets; await before apply(). */
    prepare: (update: Update, signal: AbortSignal) =>
      sheets.prepare(
        update.nodes.filter((n) => n.kind && MEDIA.includes(n.kind)),
        signal,
      ),
    /** True when sheets changed, so the composition has to be redone. */
    apply(update: Update, now: number, blendMs: number): boolean {
      let recompose = false;
      for (const id of update.removed)
        if (!meshes.remove(id)) recompose = sheets.remove(id) || recompose;
      for (const node of update.nodes) {
        const media = node.kind ? MEDIA.includes(node.kind) : sheets.all.has(node.id);
        if (media) {
          sheets.apply(node);
          recompose = true;
        } else meshes.apply(node, blendMs > 0, now);
      }
      meshes.settle(now, blendMs);
      showStep();
      ground();
      return recompose;
    },
    advance(now: number, dt: number): boolean {
      const a = meshes.advance(now);
      const b = sheets.advance(now, dt);
      if (a || b) ground();
      return a || b;
    },
    /** The id of what the ray touches first. */
    hit(raycaster: THREE.Raycaster): number | undefined {
      root.updateMatrixWorld();
      for (const { object } of raycaster.intersectObjects([meshes.root, sheets.root], true)) {
        for (let at: THREE.Object3D | null = object; at && at !== root; at = at.parent) {
          if (at.userData.stageId !== undefined && at.visible) return at.userData.stageId as number;
        }
      }
      return undefined;
    },
    dispose() {
      meshes.dispose();
      sheets.dispose();
      shadows.dispose();
      root.removeFromParent();
    },
  };
}
export type View = ReturnType<typeof createView>;
