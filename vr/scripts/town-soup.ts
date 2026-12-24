/** Everything the painter sees, as one heap of triangles with a little data each. */
import { type BufferGeometry, Color, Matrix3, Matrix4, Vector3 } from "three";

export type Kind = "matte" | "snow" | "ground" | "ice" | "water" | "rock";
export const KINDS: readonly Kind[] = ["matte", "snow", "ground", "ice", "water", "rock"];

export interface Look {
  color: number;
  kind?: Kind;
  /** Light it gives off by itself, as a colour and strength. */
  emit?: [color: number, strength: number];
  /** Id of the lit thing it belongs to, from `lamp()`. */
  light?: number;
}

export interface Lamp {
  kind: 1 | 2 | 3 | 4;
  seed: number;
}

export interface Glow {
  position: [number, number, number];
  color: [number, number, number];
  /** Which way it faces; zero shines all round. */
  facing: [number, number, number];
  power: number;
  radius: number;
}

export interface Soup {
  position: number[];
  normal: number[];
  color: number[];
  /** Per triangle: kind index, light id, layer bits, emitted r g b. */
  kind: number[];
  light: number[];
  layers: number[];
  emit: number[];
  lamps: Lamp[];
  glows: Glow[];
  /** Layer bits given to whatever is added from now on. */
  layer: number;
  add(geometry: BufferGeometry, look: Look, at?: Matrix4): void;
  lamp(kind: Lamp["kind"], seed: number): number;
  glow(position: Vector3, color: number, power: number, radius?: number, facing?: Vector3): void;
}

export function createSoup(): Soup {
  const point = new Vector3();
  const normalMatrix = new Matrix3();
  const tone = new Color();
  const soup: Soup = {
    position: [], normal: [], color: [], kind: [], light: [], layers: [], emit: [],
    lamps: [{ kind: 1, seed: 0 }],
    glows: [],
    layer: 1,
    add(geometry, look, at) {
      const flat = geometry.index ? geometry.toNonIndexed() : geometry;
      const position = flat.getAttribute("position");
      if (!flat.getAttribute("normal")) flat.computeVertexNormals();
      const normal = flat.getAttribute("normal");
      if (at) normalMatrix.getNormalMatrix(at);
      tone.setHex(look.color);
      const own = tone.clone();
      const emit = look.emit ? tone.setHex(look.emit[0]).multiplyScalar(look.emit[1]).toArray() : [0, 0, 0];
      const kind = KINDS.indexOf(look.kind ?? "matte");
      for (let i = 0; i < position.count; i++) {
        point.fromBufferAttribute(position, i);
        if (at) point.applyMatrix4(at);
        soup.position.push(point.x, point.y, point.z);
        point.fromBufferAttribute(normal, i);
        if (at) point.applyMatrix3(normalMatrix);
        point.normalize();
        soup.normal.push(point.x, point.y, point.z);
        soup.color.push(own.r, own.g, own.b);
        if (i % 3) continue;
        soup.kind.push(kind);
        soup.light.push(look.light ?? 0);
        soup.layers.push(soup.layer);
        soup.emit.push(emit[0]!, emit[1]!, emit[2]!);
      }
    },
    lamp(kind, seed) {
      soup.lamps.push({ kind, seed });
      return soup.lamps.length - 1;
    },
    glow(position, color, power, radius = 9, facing) {
      tone.setHex(color);
      soup.glows.push({ position: [position.x, position.y, position.z], color: [tone.r, tone.g, tone.b], facing: facing ? [facing.x, facing.y, facing.z] : [0, 0, 0], power, radius });
    },
  };
  return soup;
}
