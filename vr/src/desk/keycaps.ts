import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  Color,
  Mesh,
  MeshBasicMaterial,
  type MeshMatcapMaterial,
  SRGBColorSpace,
  Vector3,
} from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { AMBER, GRAPHITE, INK, PLUM, SANS, whenFonts } from "../surface";
import type { KeySpec } from "./layouts";
import { matte } from "./materials";

export const PITCH_X = 0.0345;
export const PITCH_Z = 0.031;
export const CAP = 0.01;
export const TRAVEL = 0.007;
export const DEPTH = PITCH_Z * 6;
export const WIDTH = PITCH_X * 12;
const PIXELS = 3400;
const WALNUT = "#5a3a24";
const IRIS = "#b7a1e8";

export interface Key extends KeySpec {
  x: number;
  z: number;
}

export interface Keycaps {
  caps: Mesh;
  labels: Mesh;
  keys: Key[];
  /** The keys as boxes on a plane lying on the board: x right, y away, z up. */
  spots: Box3[];
  /** The key under a board point, forgiving the gaps. */
  at(x: number, z: number): number;
  sink(index: number, down: boolean): void;
  dispose(): void;
}

function cap(key: KeySpec): { wool: string; ink: string } {
  if (key.id === "send") return { wool: AMBER, ink: GRAPHITE };
  if (key.id === "language") return { wool: IRIS, ink: GRAPHITE };
  return { wool: key.command && key.id !== "space" ? PLUM : WALNUT, ink: INK };
}

/** All caps are one mesh and all legends another, so a whole keyboard costs two draw calls. */
export function createKeycaps(rows: KeySpec[][]): Keycaps {
  const keys: Key[] = [];
  rows.forEach((row, r) => {
    let unit = 0;
    for (const spec of row) {
      keys.push({ ...spec, x: (unit + spec.width / 2 - 6) * PITCH_X, z: (r - 2.5) * PITCH_Z });
      unit += spec.width;
    }
  });

  const canvas = document.createElement("canvas");
  canvas.width = Math.round(WIDTH * PIXELS);
  canvas.height = Math.round(DEPTH * PIXELS);
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  texture.anisotropy = 8;
  const draw = () => {
    const g = canvas.getContext("2d")!;
    g.clearRect(0, 0, canvas.width, canvas.height);
    g.textAlign = "center";
    g.textBaseline = "middle";
    for (const key of keys) {
      const size = key.label.length > 2 ? 0.0095 : 0.0155;
      g.font = `800 ${size * PIXELS}px ${SANS}`;
      g.fillStyle = cap(key).ink;
      g.fillText(
        key.label,
        (key.x + WIDTH / 2) * PIXELS,
        (key.z + DEPTH / 2) * PIXELS + 2,
        (key.width * PITCH_X - 0.008) * PIXELS,
      );
    }
    texture.needsUpdate = true;
  };
  draw();
  whenFonts(draw);

  const color = new Color();
  const parts = keys.map((key) => {
    const geometry = new RoundedBoxGeometry(
      key.width * PITCH_X - 0.0034,
      CAP,
      PITCH_Z - 0.0034,
      // One smooth-shaded step per edge: with three the keys weigh a third of the whole room.
      1,
      0.0036,
    );
    geometry.translate(key.x, CAP / 2, key.z);
    color.set(cap(key).wool);
    const count = geometry.getAttribute("position").count;
    const colors = new Float32Array(count * 3);
    for (let i = 0; i < count; i++) color.toArray(colors, i * 3);
    geometry.setAttribute("color", new BufferAttribute(colors, 3));
    return geometry;
  });
  const merged = mergeGeometries(parts)!;
  const perKey = parts[0]!.getAttribute("position").count;
  for (const part of parts) part.dispose();
  const material: MeshMatcapMaterial = matte(0xffffff).clone();
  material.vertexColors = true;
  const caps = new Mesh(merged, material);

  const position = new Float32Array(keys.length * 12);
  const uv = new Float32Array(keys.length * 8);
  const index: number[] = [];
  keys.forEach((key, i) => {
    const half = (key.width * PITCH_X) / 2 - 0.002;
    const deep = PITCH_Z / 2 - 0.002;
    const corners = [
      [key.x - half, key.z - deep],
      [key.x + half, key.z - deep],
      [key.x - half, key.z + deep],
      [key.x + half, key.z + deep],
    ];
    corners.forEach(([x, z], c) => {
      position.set([x!, CAP + 0.0004, z!], i * 12 + c * 3);
      uv.set([x! / WIDTH + 0.5, 0.5 - z! / DEPTH], i * 8 + c * 2);
    });
    const at = i * 4;
    index.push(at, at + 2, at + 1, at + 1, at + 2, at + 3);
  });
  const quads = new BufferGeometry();
  quads.setAttribute("position", new BufferAttribute(position, 3));
  quads.setAttribute("uv", new BufferAttribute(uv, 2));
  quads.setIndex(index);
  const legends = new MeshBasicMaterial({
    map: texture,
    transparent: true,
    depthWrite: false,
    toneMapped: false,
  });
  const labels = new Mesh(quads, legends);

  const sunk = new Set<number>();
  return {
    caps,
    labels,
    keys,
    spots: keys.map((key) => {
      const half = (key.width * PITCH_X - 0.0034) / 2;
      const deep = (PITCH_Z - 0.0034) / 2;
      return new Box3(
        new Vector3(key.x - half, -key.z - deep, 0),
        new Vector3(key.x + half, -key.z + deep, CAP),
      );
    }),
    at(x, z) {
      let best = -1;
      let distance = Infinity;
      for (let i = 0; i < keys.length; i++) {
        const key = keys[i]!;
        const dx = Math.max(0, Math.abs(x - key.x) - (key.width * PITCH_X) / 2);
        const dz = Math.abs(z - key.z);
        const d = dx * 4 + dz;
        if (dx < 0.006 && dz < PITCH_Z * 0.62 && d < distance) {
          distance = d;
          best = i;
        }
      }
      return best;
    },
    sink(i, down) {
      if (sunk.has(i) === down) return;
      if (down) sunk.add(i);
      else sunk.delete(i);
      const shift = down ? -TRAVEL : TRAVEL;
      const solid = merged.getAttribute("position") as BufferAttribute;
      for (let v = i * perKey; v < (i + 1) * perKey; v++) solid.setY(v, solid.getY(v) + shift);
      const flat = quads.getAttribute("position") as BufferAttribute;
      for (let v = i * 4; v < i * 4 + 4; v++) flat.setY(v, flat.getY(v) + shift);
      solid.needsUpdate = flat.needsUpdate = true;
    },
    dispose() {
      merged.dispose();
      quads.dispose();
      material.dispose();
      legends.dispose();
      texture.dispose();
      caps.removeFromParent();
      labels.removeFromParent();
    },
  };
}
