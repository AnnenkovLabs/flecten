import type { Limits, MediaKind, MediaSpec, NodeKind } from "./protocol";
import { check, inRange, isId, isObject, mediaSpec } from "./validate-media";

export interface MaterialData {
  color: number[];
  emissive: number[];
  opacity: number;
  roughness: number;
  metalness: number;
  side: 0 | 1 | 2;
  vertexColors: boolean;
  size: number;
  wireframe: boolean;
}
export interface GeometryData {
  position: Float32Array;
  normal?: Float32Array;
  color?: Float32Array;
  index?: Uint32Array;
}
export interface NodeState {
  /** The object directly under the scene that contains this one (itself for those). */
  top: number;
  step: number;
  /** The author has not placed it: the stage lays it out. */
  managed: boolean;
  /** The author rotated it: it does not turn to the person by itself. */
  turned: boolean;
}
export interface NodeUpdate {
  id: number;
  kind?: NodeKind;
  name?: string;
  /** The author's line that made it. */
  at?: number;
  state?: NodeState;
  spec?: MediaSpec;
  matrix?: Float32Array;
  visible?: boolean;
  geometry?: GeometryData;
  material?: MaterialData;
  instances?: { matrices: Float32Array; colors?: Float32Array };
}
export interface Update {
  animated: boolean;
  errors: string[];
  nodes: NodeUpdate[];
  removed: number[];
  triangles: number;
  objects: number;
  /** Sentences to speak: [id, text]. */
  says: [number, string][];
  /** Objects that move() is carrying right now. */
  busy: number[];
  /** The author's lines that made something never put on the stage. */
  unshown: number[];
}

const KINDS: readonly string[] = [
  "mesh",
  "instanced",
  "line",
  "segments",
  "loop",
  "points",
  "text",
  "code",
  "picture",
  "lift",
];
const MEDIA: readonly string[] = ["text", "code", "picture", "lift"];

interface Entry {
  kind: NodeKind;
  vertices: number;
  elements: number;
  instances: number;
  media: boolean;
  lines?: number;
}

/** Every message from the sandbox is hostile: this is the only way into the room. Throws on anything off-schema. */
export function createValidator(
  limits: Limits,
  pictures: ReadonlySet<string> = new Set(),
): (json: string, buffers: unknown) => Update {
  const registry = new Map<number, Entry>();
  let said = 0;

  return (json, buffers) => {
    check(typeof json === "string" && json.length <= limits.json, "scene update is too large");
    check(
      Array.isArray(buffers) && buffers.every((b) => b instanceof ArrayBuffer),
      "buffers must be array buffers",
    );
    const list = buffers as ArrayBuffer[];
    const total = list.reduce((sum, b) => sum + b.byteLength, 0);
    check(total <= limits.bytes, `geometry over ${limits.bytes} bytes in one update`);
    const data: unknown = JSON.parse(json);
    check(
      isObject(data) &&
        Array.isArray(data.nodes) &&
        Array.isArray(data.removed) &&
        Array.isArray(data.errors),
      "bad scene update",
    );
    check(
      data.nodes.length <= limits.drawCalls,
      `too many drawn objects, limit ${limits.drawCalls}`,
    );
    check(data.removed.length <= limits.drawCalls && data.removed.every(isId), "bad removal list");
    for (const id of data.removed as number[]) registry.delete(id);

    const nodes = data.nodes.map((raw: unknown): NodeUpdate => {
      check(isObject(raw) && isId(raw.id), "bad node");
      const name = typeof raw.name === "string" ? raw.name.slice(0, 40) : "object";
      const known = registry.get(raw.id);
      const kind = known?.kind ?? (raw.kind as NodeKind);
      check(KINDS.includes(kind), `${name}: object type is not accepted`);
      const media = MEDIA.includes(kind);
      const entry: Entry = known ?? { kind, vertices: 0, elements: 0, instances: 1, media };
      const node: NodeUpdate = { id: raw.id };
      if (!known) {
        node.kind = kind;
        node.name = typeof raw.name === "string" ? raw.name.slice(0, 40) : "";
        node.at = isId(raw.at) ? raw.at : 0;
        check(
          raw.matrix !== undefined &&
            raw.state !== undefined &&
            (media
              ? raw.spec !== undefined
              : raw.geometry !== undefined && raw.material !== undefined),
          `${name}: incomplete object`,
        );
        check(kind !== "instanced" || raw.instances !== undefined, `${name}: instances missing`);
      }
      const floats = (ref: unknown, what: string, stride: number, max = limits.coordinate) => {
        check(
          isId(ref) && ref < list.length && list[ref]!.byteLength % (4 * stride) === 0,
          `${name}: bad ${what} buffer`,
        );
        const array = new Float32Array(list[ref]!);
        for (let i = 0; i < array.length; i++) {
          check(
            array[i]! >= -max && array[i]! <= max,
            `${name}: ${what} contains NaN, Infinity or a value beyond ${max}`,
          );
        }
        return array;
      };
      if (raw.matrix !== undefined) {
        const m = raw.matrix;
        check(
          Array.isArray(m) &&
            m.length === 16 &&
            m.every((v) => inRange(v, -limits.coordinate, limits.coordinate)),
          `${name}: transform contains NaN, Infinity or a value beyond ${limits.coordinate}`,
        );
        node.matrix = Float32Array.from(m as number[]);
      }
      if (raw.visible !== undefined) {
        check(typeof raw.visible === "boolean", `${name}: bad visible`);
        node.visible = raw.visible;
      }
      if (raw.state !== undefined) {
        const t = raw.state;
        check(
          isObject(t) &&
            isId(t.top) &&
            isId(t.step) &&
            t.step <= limits.says &&
            typeof t.managed === "boolean" &&
            typeof t.turned === "boolean",
          `${name}: bad state`,
        );
        node.state = { top: t.top, step: t.step, managed: t.managed, turned: t.turned };
      }
      if (raw.spec !== undefined) {
        check(media && !known, `${name}: bad description`);
        node.spec = mediaSpec(
          kind as MediaKind,
          raw.spec,
          limits,
          pictures,
          (id) => registry.get(id)?.lines,
        );
        if (kind === "code") entry.lines = (node.spec as { lines: string[] }).lines.length;
      }
      if (raw.geometry !== undefined) {
        const g = raw.geometry;
        check(!media && isObject(g), `${name}: bad geometry`);
        const position = floats(g.position, "position", 3);
        const vertices = position.length / 3;
        const geometry: GeometryData = { position };
        for (const key of ["normal", "color"] as const) {
          if (g[key] === undefined) continue;
          geometry[key] = floats(g[key], key, 3);
          check(
            geometry[key]!.length === position.length,
            `${name}: ${key} count differs from position count`,
          );
        }
        if (g.index !== undefined) {
          check(
            isId(g.index) && g.index < list.length && list[g.index]!.byteLength % 4 === 0,
            `${name}: bad index buffer`,
          );
          const index = new Uint32Array(list[g.index]!);
          for (let i = 0; i < index.length; i++)
            check(
              index[i]! < vertices,
              `${name}: index ${index[i]} is outside the ${vertices} vertices`,
            );
          geometry.index = index;
        }
        entry.vertices = vertices;
        entry.elements = geometry.index?.length ?? vertices;
        node.geometry = geometry;
      }
      if (raw.material !== undefined) {
        const m = raw.material;
        const rgb = (v: unknown) =>
          Array.isArray(v) && v.length === 3 && v.every((c) => inRange(c, 0, 100));
        check(
          !media &&
            isObject(m) &&
            rgb(m.color) &&
            rgb(m.emissive) &&
            inRange(m.opacity, 0, 1) &&
            inRange(m.roughness, 0, 1) &&
            inRange(m.metalness, 0, 1) &&
            (m.side === 0 || m.side === 1 || m.side === 2) &&
            inRange(m.size, 0, 1) &&
            typeof m.vertexColors === "boolean" &&
            typeof m.wireframe === "boolean",
          `${name}: material value out of range (colour, opacity, roughness, metalness 0..1, size 0..1 m)`,
        );
        const {
          color,
          emissive,
          opacity,
          roughness,
          metalness,
          side,
          size,
          vertexColors,
          wireframe,
        } = m as unknown as MaterialData;
        node.material = {
          color,
          emissive,
          opacity,
          roughness,
          metalness,
          side,
          size,
          vertexColors,
          wireframe,
        };
      }
      if (raw.instances !== undefined) {
        const i = raw.instances;
        check(kind === "instanced" && isObject(i), `${name}: bad instances`);
        const matrices = floats(i.matrices, "instance matrix", 16);
        entry.instances = matrices.length / 16;
        node.instances = { matrices };
        if (i.colors !== undefined) {
          node.instances.colors = floats(i.colors, "instance colour", 3);
          check(
            node.instances.colors.length === entry.instances * 3,
            `${name}: instance colour count differs from instance count`,
          );
        }
      }
      registry.set(raw.id, entry);
      return node;
    });

    let triangles = 0;
    let vertices = 0;
    let sheets = 0;
    for (const entry of registry.values()) {
      vertices += entry.vertices;
      if (entry.media) sheets++;
      else if (entry.kind === "mesh" || entry.kind === "instanced")
        triangles += Math.floor(entry.elements / 3) * entry.instances;
    }
    check(
      triangles <= limits.triangles,
      `too many triangles: ${triangles}, limit ${limits.triangles}`,
    );
    check(
      registry.size <= limits.drawCalls,
      `too many drawn objects: ${registry.size}, limit ${limits.drawCalls}`,
    );
    check(
      sheets <= limits.media,
      `too many texts, code sheets and pictures: ${sheets}, limit ${limits.media}`,
    );
    check(vertices <= limits.vertices, `too many vertices: ${vertices}, limit ${limits.vertices}`);

    check(
      Array.isArray(data.says) && data.says.length <= limits.saysAtOnce,
      `at most ${limits.saysAtOnce} sentences at once; await each say() or step()`,
    );
    const says = data.says.map((raw: unknown): [number, string] => {
      check(
        Array.isArray(raw) &&
          isId(raw[0]) &&
          typeof raw[1] === "string" &&
          raw[1].length <= limits.sayChars,
        "bad sentence",
      );
      return [raw[0], raw[1]];
    });
    said += says.length;
    check(said <= limits.says, `at most ${limits.says} sentences in one play`);
    const ids = (v: unknown): number[] =>
      Array.isArray(v) ? v.slice(0, limits.drawCalls).filter(isId) : [];

    return {
      animated: data.animated === true,
      errors: data.errors.slice(0, 5).map((e) => String(e).slice(0, 300)),
      nodes,
      removed: data.removed as number[],
      triangles,
      objects: registry.size,
      says,
      busy: ids(data.busy),
      unshown: ids(data.unshown),
    };
  };
}
