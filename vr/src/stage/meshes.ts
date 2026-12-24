import * as THREE from "three";
import { materialFor } from "./material";
import type { MeshKind } from "./protocol";
import type { GeometryData, MaterialData, NodeState, NodeUpdate } from "./validate";

type Drawn = THREE.Mesh | THREE.InstancedMesh | THREE.Line | THREE.Points;

interface Blend {
  from: Float32Array;
  to: Float32Array;
  target: ArrayLike<number> & { [index: number]: number };
  done(): void;
}
export interface MeshEntry {
  kind: MeshKind;
  object: Drawn;
  data?: MaterialData;
  state: NodeState;
  name: string;
  at: number;
  /** Where it first stood, to tell whether the author has moved it. */
  first: THREE.Vector3;
}
/** Everything under one object of the scene: it grows from the table as one. */
export interface Top {
  group: THREE.Group;
  born: number;
  pivot?: THREE.Vector3;
}

export interface Meshes {
  root: THREE.Group;
  all: Map<number, MeshEntry>;
  tops: Map<number, Top>;
  /** `blend` spreads transform changes over `duration` instead of jumping. */
  apply(node: NodeUpdate, blend: boolean, now: number): void;
  remove(id: number): boolean;
  settle(now: number, duration: number): void;
  /** Advances growing and interpolation; true when something moved. */
  advance(now: number): boolean;
  dispose(): void;
}

const GROW_MS = 420;
const STAGGER_MS = 140;

function release(object: Drawn): void {
  (object.material as THREE.Material).dispose();
  object.geometry.dispose();
  if (object instanceof THREE.InstancedMesh) object.dispose();
}

function setGeometry(object: Drawn, data: GeometryData, lit: boolean): void {
  let geometry = object.geometry;
  const fits = (name: string, array?: ArrayLike<number>) =>
    geometry.getAttribute(name)?.array.length === array?.length;
  const reusable =
    fits("position", data.position) &&
    fits("color", data.color) &&
    (!data.normal || fits("normal", data.normal)) &&
    geometry.index?.count === data.index?.length;
  if (!reusable) {
    geometry.dispose();
    geometry = object.geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.BufferAttribute(data.position, 3));
    if (data.normal) geometry.setAttribute("normal", new THREE.BufferAttribute(data.normal, 3));
    if (data.color) geometry.setAttribute("color", new THREE.BufferAttribute(data.color, 3));
    if (data.index) geometry.setIndex(new THREE.BufferAttribute(data.index, 1));
  } else {
    for (const name of ["position", "normal", "color"] as const) {
      const attribute = geometry.getAttribute(name) as THREE.BufferAttribute | undefined;
      const array = data[name];
      if (!attribute || !array) continue;
      attribute.array.set(array);
      attribute.needsUpdate = true;
    }
    if (data.index) {
      geometry.index!.array.set(data.index);
      geometry.index!.needsUpdate = true;
    }
  }
  if (lit && !data.normal) geometry.computeVertexNormals();
  geometry.computeBoundingSphere();
  geometry.boundingBox = null;
}

export function createMeshes(): Meshes {
  const root = new THREE.Group();
  const all = new Map<number, MeshEntry>();
  const tops = new Map<number, Top>();
  const blends = new Map<string, Blend>();
  const size = new THREE.Vector3();
  const box = new THREE.Box3();
  let started = 0;
  let duration = 0;
  let queue = 0;

  const topOf = (id: number, now: number): Top => {
    let top = tops.get(id);
    if (!top) {
      queue = Math.max(now, queue + STAGGER_MS);
      top = { group: new THREE.Group(), born: queue };
      top.group.matrixAutoUpdate = false;
      top.group.scale.setScalar(0);
      top.group.updateMatrix();
      root.add(top.group);
      tops.set(id, top);
    }
    return top;
  };

  const create = (node: NodeUpdate, now: number): MeshEntry => {
    const kind = node.kind as MeshKind;
    const geometry = new THREE.BufferGeometry();
    const object: Drawn =
      kind === "instanced"
        ? new THREE.InstancedMesh(geometry, undefined, node.instances!.matrices.length / 16)
        : kind === "mesh"
          ? new THREE.Mesh(geometry)
          : kind === "points"
            ? new THREE.Points(geometry)
            : kind === "segments"
              ? new THREE.LineSegments(geometry)
              : kind === "loop"
                ? new THREE.LineLoop(geometry)
                : new THREE.Line(geometry);
    object.matrixAutoUpdate = false;
    object.castShadow = kind === "mesh" || kind === "instanced";
    object.userData.stageId = node.id;
    topOf(node.state!.top, now).group.add(object);
    const first = new THREE.Vector3().setFromMatrixPosition(
      new THREE.Matrix4().fromArray(node.matrix!),
    );
    return { kind, object, state: node.state!, name: node.name!, at: node.at!, first };
  };

  const move = (
    key: string,
    target: Blend["target"],
    to: Float32Array,
    blend: boolean,
    done: () => void,
  ) => {
    if (blend) {
      blends.set(key, { from: Float32Array.from(target), to, target, done });
      return;
    }
    blends.delete(key);
    for (let i = 0; i < to.length; i++) target[i] = to[i]!;
    done();
  };

  const apply = (node: NodeUpdate, blend: boolean, now: number) => {
    const fresh = !all.has(node.id);
    const entry = all.get(node.id) ?? create(node, now);
    all.set(node.id, entry);
    if (node.state) {
      entry.state = node.state;
      const top = topOf(node.state.top, now).group;
      if (entry.object.parent !== top) top.add(entry.object);
    }
    const count = node.instances ? node.instances.matrices.length / 16 : 0;

    if (entry.object instanceof THREE.InstancedMesh && count > entry.object.instanceMatrix.count) {
      const old = entry.object;
      const grown = new THREE.InstancedMesh(old.geometry, old.material, count);
      grown.matrixAutoUpdate = false;
      grown.castShadow = true;
      grown.userData.stageId = node.id;
      grown.matrix.copy(old.matrix);
      grown.visible = old.visible;
      old.parent!.add(grown);
      old.removeFromParent();
      old.dispose();
      blends.delete(`m${node.id}`);
      entry.object = grown;
    }
    const { object, kind } = entry;
    if (node.material) entry.data = node.material;
    const data = entry.data;
    const lit = (kind === "mesh" || kind === "instanced") && !data?.wireframe;
    if (node.geometry) setGeometry(object, node.geometry, lit);
    if (data && (node.material || node.geometry)) {
      const vertexColors = data.vertexColors && object.geometry.hasAttribute("color");
      object.material = materialFor(
        kind,
        data,
        vertexColors,
        fresh ? undefined : (object.material as THREE.Material),
      );
    }
    if (node.instances && object instanceof THREE.InstancedMesh) {
      const { matrices, colors } = node.instances;
      const sameCount = !fresh && object.count === count;
      object.count = count;
      const done = () => {
        object.instanceMatrix.needsUpdate = true;
        object.boundingSphere = null;
        object.boundingBox = null;
      };
      move(`i${node.id}`, object.instanceMatrix.array, matrices, blend && sameCount, done);
      if (colors) {
        if (object.instanceColor && object.instanceColor.array.length >= colors.length) {
          object.instanceColor.array.set(colors);
          object.instanceColor.needsUpdate = true;
        } else object.instanceColor = new THREE.InstancedBufferAttribute(colors, 3);
      }
    }
    if (node.matrix) {
      move(
        `m${node.id}`,
        object.matrix.elements,
        node.matrix,
        blend && !fresh,
        () => (object.matrixWorldNeedsUpdate = true),
      );
    }
    if (node.visible !== undefined) object.visible = node.visible;
  };

  /** Pop: overshoots a little, scaled about the middle of its base. */
  const grow = (top: Top, now: number): boolean => {
    const t = Math.min(1, Math.max(0, (now - top.born) / GROW_MS));
    if (!top.pivot) {
      box.makeEmpty();
      for (const child of top.group.children as Drawn[]) {
        child.geometry.boundingBox ?? child.geometry.computeBoundingBox();
        if (!child.geometry.boundingBox!.isEmpty())
          box.union(child.geometry.boundingBox!.clone().applyMatrix4(child.matrix));
      }
      top.pivot = box.isEmpty() ? new THREE.Vector3() : box.getCenter(size).setY(box.min.y).clone();
    }
    const scale = t === 0 ? 0 : 1 + 2.4 * (t - 1) ** 3 + 1.4 * (t - 1) ** 2;
    const { x, y, z } = top.pivot;
    top.group.matrix
      .makeScale(scale, scale, scale)
      .setPosition(x * (1 - scale), y * (1 - scale), z * (1 - scale));
    top.group.matrixWorldNeedsUpdate = true;
    return t < 1;
  };
  const grown = new Set<Top>();

  return {
    root,
    all,
    tops,
    apply,
    remove(id) {
      const entry = all.get(id);
      if (!entry) return false;
      const parent = entry.object.parent;
      entry.object.removeFromParent();
      release(entry.object);
      all.delete(id);
      blends.delete(`m${id}`);
      blends.delete(`i${id}`);
      if (parent && !parent.children.length) {
        parent.removeFromParent();
        for (const [key, top] of tops) if (top.group === parent) tops.delete(key);
      }
      return true;
    },
    settle(now, ms) {
      started = now;
      duration = ms;
    },
    advance(now) {
      let moving = false;
      for (const top of tops.values()) {
        if (grown.has(top)) continue;
        if (!grow(top, now)) grown.add(top);
        moving = true;
      }
      if (!blends.size) return moving;
      const t = Math.min(1, (now - started) / duration);
      // Element-wise matrix blending: the steps are at most 1/18 s apart, too small for the shrink to show.
      for (const [key, { from, to, target, done }] of blends) {
        for (let i = 0; i < to.length; i++) target[i] = from[i]! + (to[i]! - from[i]!) * t;
        done();
        if (t === 1) blends.delete(key);
      }
      return true;
    },
    dispose() {
      for (const { object } of all.values()) release(object);
      all.clear();
      tops.clear();
      root.removeFromParent();
    },
  };
}
