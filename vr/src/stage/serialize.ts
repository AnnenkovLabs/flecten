import type * as Three from "three";
import type { Limits, NodeKind } from "./protocol";

// Runs inside QuickJS, shipped there with Function.prototype.toString(): reference nothing outside its own body.
export function createSerializer(
  THREE: typeof Three,
  root: Three.Group,
  limits: Limits,
  steps: () => number,
) {
  const sent = new Map<
    number,
    {
      geometry: string;
      material: string;
      matrix: string;
      instances: string;
      visible: boolean;
      state: string;
    }
  >();
  const serials = new WeakMap<object, number>();
  let serial = 0;
  const identity = (value: object) => serials.get(value) ?? (serials.set(value, ++serial), serial);
  const stamp = (a: any) =>
    a ? `${identity(a)}.${a.isInterleavedBufferAttribute ? a.data.version : a.version}` : "";
  const plainHook = THREE.Material.prototype.onBeforeCompile;

  const fail = (object: any, problem: string): never => {
    throw new Error(
      `${object.type}${object.name ? ` "${String(object.name).slice(0, 40)}"` : ""}: ${problem}`,
    );
  };

  const kindOf = (o: any): NodeKind | undefined => {
    if (o.userData.stage) return o.userData.stage.type;
    if (o.isSprite || o.isSkinnedMesh || o.isBatchedMesh)
      fail(o, "not supported; use Mesh, InstancedMesh, Line, LineSegments, Points or text()");
    if (o.isInstancedMesh) return "instanced";
    if (o.isMesh) return "mesh";
    if (o.isLineSegments) return "segments";
    if (o.isLineLoop) return "loop";
    if (o.isLine) return "line";
    if (o.isPoints) return "points";
    return undefined;
  };

  const materialOf = (o: any) => {
    const m = o.material;
    if (Array.isArray(m)) fail(o, "material arrays are not supported; use one material per object");
    if (m.isShaderMaterial || m.isRawShaderMaterial || m.onBeforeCompile !== plainHook)
      fail(o, "custom shaders are not supported");
    for (const key in m)
      if (m[key]?.isTexture)
        fail(
          o,
          `textures are not supported (material.${key}); use colours, vertex colours, text() or picture()`,
        );
    const rgb = (c: any, scale = 1) => (c ? [c.r * scale, c.g * scale, c.b * scale] : null);
    return {
      color: rgb(m.color) ?? [1, 1, 1],
      emissive: rgb(m.emissive, m.emissiveIntensity) ?? [0, 0, 0],
      opacity: m.transparent ? m.opacity : 1,
      roughness: m.roughness ?? 1,
      metalness: m.metalness ?? 0,
      side: m.side,
      vertexColors: !!m.vertexColors,
      size: m.size ?? 0.01,
      wireframe: !!m.wireframe,
    };
  };

  /** Number of indices (or vertices) that are drawn, after drawRange. */
  const drawn = (o: any) => {
    const g = o.geometry;
    const position = g.attributes.position;
    if (!position) return { start: 0, count: 0 };
    const total: number = g.index ? g.index.count : position.count;
    const { start, count } = g.drawRange;
    if (!(start >= 0) || !(count >= 0))
      fail(o, `geometry.drawRange must not be negative (start ${start}, count ${count})`);
    const first = Math.min(Math.floor(start), total);
    return { start: first, count: Math.floor(Math.min(count, total - first)) };
  };

  const vectors = (a: any, from: number, count: number): Float32Array => {
    if (
      !a.isInterleavedBufferAttribute &&
      !a.normalized &&
      a.itemSize === 3 &&
      a.array instanceof Float32Array
    ) {
      return a.array.slice(from * 3, (from + count) * 3);
    }
    const out = new Float32Array(count * 3);
    for (let i = 0; i < count; i++) {
      out[i * 3] = a.getX(from + i);
      out[i * 3 + 1] = a.getY(from + i);
      out[i * 3 + 2] = a.getZ(from + i);
    }
    return out;
  };

  const isMedia = (kind: NodeKind) =>
    kind === "text" || kind === "code" || kind === "picture" || kind === "lift";

  return function serialize() {
    root.updateMatrixWorld();
    const found: { o: any; kind: NodeKind; visible: boolean; top: number }[] = [];
    let triangles = 0;
    let media = 0;
    const visit = (o: any, visible: boolean, top: number) => {
      const shown = visible && o.visible;
      const kind = kindOf(o);
      if (kind && isMedia(kind)) media++;
      else if (kind) {
        if (
          kind === "instanced" &&
          !(Number.isInteger(o.count) && o.count >= 0 && o.count <= o.instanceMatrix.count)
        ) {
          fail(o, `instance count ${o.count} is outside 0..${o.instanceMatrix.count}`);
        }
        const range = drawn(o);
        if (kind === "mesh" || kind === "instanced")
          triangles += Math.floor(range.count / 3) * (kind === "instanced" ? o.count : 1);
      }
      if (kind) found.push({ o, kind, top, visible: shown && o.material?.visible !== false });
      for (const child of o.children) visit(child, shown, top || child.id);
    };
    visit(root, true, 0);
    if (triangles > limits.triangles)
      throw new Error(`too many triangles: ${triangles}, limit ${limits.triangles}`);
    if (found.length > limits.drawCalls)
      throw new Error(
        `too many drawn objects: ${found.length}, limit ${limits.drawCalls}; use InstancedMesh`,
      );
    if (media > limits.media)
      throw new Error(`too many texts, code sheets and pictures: ${media}, limit ${limits.media}`);

    const buffers: ArrayBuffer[] = [];
    let bytes = 0;
    const put = (array: Float32Array | Uint32Array) => {
      bytes += array.byteLength;
      if (bytes > limits.bytes)
        throw new Error(
          `geometry over ${limits.bytes} bytes in one update; use fewer segments or InstancedMesh`,
        );
      return buffers.push(array.buffer as ArrayBuffer) - 1;
    };
    const nodes: object[] = [];
    const alive = new Set<number>();
    for (const { o, kind, visible, top } of found) {
      alive.add(o.id);
      const old = sent.get(o.id);
      const node: any = { id: o.id };
      // A lifted line keeps its own matrix: the stage places it relative to its sheet.
      const elements: number[] = kind === "lift" ? o.matrix.elements : o.matrixWorld.elements;
      const next = {
        geometry: "",
        material: "",
        matrix: elements.join(),
        instances: "",
        visible,
        state: "",
      };
      if (!old) {
        node.kind = kind;
        node.name = String(o.name || o.userData.stage?.spec.text || "").slice(0, 40);
        node.at = o.userData.stage?.at ?? 0;
      }
      if (old?.matrix !== next.matrix) node.matrix = elements;
      if (old?.visible !== visible) node.visible = visible;
      const home = o.userData.home ?? [0, 0, 0];
      const p = o.position;
      o.userData.step ??= steps();
      const state = {
        top,
        step: o.userData.step,
        managed:
          o.parent === root && Math.hypot(p.x - home[0], p.y - home[1], p.z - home[2]) <= 1e-6,
        turned: o.quaternion.w < 0.99999,
      };
      next.state = JSON.stringify(state);
      if (old?.state !== next.state) node.state = state;
      if (isMedia(kind)) {
        if (!old) node.spec = o.userData.stage.spec;
      } else {
        const g = o.geometry;
        const { position, normal, color } = g.attributes;
        const material = materialOf(o);
        next.material = JSON.stringify(material);
        if (old?.material !== next.material) node.material = material;
        next.geometry = [
          stamp(position),
          stamp(normal),
          stamp(color),
          stamp(g.index),
          g.drawRange.start,
          g.drawRange.count,
        ].join();
        if (old?.geometry !== next.geometry) {
          const range = drawn(o);
          // Indexed geometry keeps every vertex; otherwise drawRange selects the vertices themselves.
          const from = g.index ? 0 : range.start;
          const count = g.index ? (position?.count ?? 0) : range.count;
          node.geometry = {
            position: put(position ? vectors(position, from, count) : new Float32Array(0)),
          };
          if (g.index)
            node.geometry.index = put(
              Uint32Array.from(g.index.array.subarray(range.start, range.start + range.count)),
            );
          if (normal) node.geometry.normal = put(vectors(normal, from, count));
          if (color) node.geometry.color = put(vectors(color, from, count));
        }
        if (kind === "instanced") {
          next.instances = `${o.count},${stamp(o.instanceMatrix)},${stamp(o.instanceColor)}`;
          if (old?.instances !== next.instances) {
            node.instances = { matrices: put(o.instanceMatrix.array.slice(0, o.count * 16)) };
            if (o.instanceColor)
              node.instances.colors = put(o.instanceColor.array.slice(0, o.count * 3));
          }
        }
      }
      sent.set(o.id, next);
      if (Object.keys(node).length > 1) nodes.push(node);
    }
    const removed: number[] = [];
    for (const id of sent.keys()) if (!alive.has(id)) removed.push(id);
    for (const id of removed) sent.delete(id);
    return { nodes, removed, buffers };
  };
}
