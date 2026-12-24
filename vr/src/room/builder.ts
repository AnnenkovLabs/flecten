import { BufferAttribute, type BufferGeometry, Euler, Matrix4, Quaternion, Vector3 } from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { type Atlas, type Chart, packAtlas } from "./atlas";
import { paint, project } from "./geometry";

/** Layers of the grain texture array. */
export const TEXTURES = { paper: 0, wood: 1, plaster: 2, wool: 3, top: 4 } as const;
export type Texture = keyof typeof TEXTURES;
/**
 * What a part hangs on: the room itself, the table, the teammate's side, which moves with its stool, or a
 * door leaf or wreath of one door, which the runtime moves or hides by itself.
 */
export type Group = "room" | "table" | "side" | `leaf${number}` | `wreath${number}`;
export type Surface = "plain" | "oiled" | "rug";

export interface Look {
  color: number;
  at?: readonly [number, number, number];
  turn?: readonly [number, number, number];
  texture?: Texture;
  group?: Group;
  grainTurn?: boolean;
  shade?: (p: Vector3) => number;
  /** Lightmap texel size in metres. Without it the surface keeps vertex light. */
  lit?: number;
  /** Surfaces sharing a chart share one planar lightmap; these also keep a bake without the table. */
  chart?: "floor" | "rug";
  /** A surface with a shader of its own: the oiled table top, the braided rug. */
  surface?: Surface;
  /** Occludes light in the bake but is never drawn. */
  ghost?: boolean;
  /** Moved or hidden at runtime: it takes baked light and throws no shadow. */
  loose?: boolean;
}
export interface Static {
  geometry: BufferGeometry;
  group: Group;
  lit: boolean;
  ghost: boolean;
  loose: boolean;
  surface: Surface;
}

const TILE: Record<Texture, number> = { wood: 0.9, plaster: 1.6, wool: 0.2, paper: 0.45, top: 1.6 };

interface Bucket {
  list: BufferGeometry[];
  group: Group;
  lit: boolean;
  ghost: boolean;
  loose: boolean;
  surface: Surface;
}

export class Builder {
  private buckets = new Map<string, Bucket>();
  private charts: Chart[] = [];
  private shared = new Map<string, Chart>();

  add(geometries: BufferGeometry | BufferGeometry[], look: Look): void {
    const { texture = "paper", group = "room", ghost = false, surface = "plain" } = look;
    const loose = look.loose ?? false;
    const lit = look.lit !== undefined;
    const matrix = new Matrix4().compose(
      new Vector3(...(look.at ?? [0, 0, 0])),
      new Quaternion().setFromEuler(new Euler(...(look.turn ?? [0, 0, 0]))),
      new Vector3(1, 1, 1),
    );
    const key = `${group}/${lit}/${ghost}/${loose}/${surface}`;
    let bucket = this.buckets.get(key);
    if (!bucket) {
      bucket = { list: [], group, lit, ghost, loose, surface };
      this.buckets.set(key, bucket);
    }
    for (let geometry of [geometries].flat()) {
      if (!geometry.index)
        geometry.setIndex([...Array(geometry.getAttribute("position").count).keys()]);
      // Grain and shade follow the object, not the room.
      project(geometry, TILE[texture], look.grainTurn ?? false);
      paint(geometry, look.color, look.shade);
      geometry.applyMatrix4(matrix);
      const count = geometry.getAttribute("position").count;
      geometry.setAttribute(
        "layer",
        new BufferAttribute(new Float32Array(count).fill(TEXTURES[texture]), 1),
      );
      if (lit) {
        geometry.setAttribute("lmUv", new BufferAttribute(new Float32Array(count * 2), 2));
        geometry.setAttribute("lmAway", new BufferAttribute(new Float32Array(count * 2), 2));
        this.chartFor(geometry, look);
      } else if (geometry.getAttribute("chart")) {
        geometry = geometry.clone();
        geometry.deleteAttribute("chart");
      }
      bucket.list.push(geometry);
    }
  }

  private chartFor(geometry: BufferGeometry, look: Look): void {
    let chart = look.chart && this.shared.get(look.chart);
    if (!chart) {
      chart = {
        parts: [],
        texel: look.lit!,
        away: look.chart !== undefined,
        flat: look.chart !== undefined,
      };
      this.charts.push(chart);
      if (look.chart) this.shared.set(look.chart, chart);
    }
    chart.parts.push(geometry);
  }

  finish(): { statics: Static[]; atlas: Atlas } {
    const atlas = packAtlas(this.charts);
    const statics = [...this.buckets.values()].map(({ list, ...rest }) => {
      for (const geometry of list) geometry.deleteAttribute("chart");
      return { ...rest, geometry: mergeGeometries(list)! };
    });
    return { statics, atlas };
  }
}
