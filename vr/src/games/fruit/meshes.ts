// Every fruit of a kind in one draw: the whole ones, and the cut ones with their two planes.
import {
  DynamicDrawUsage,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  type Matrix4,
  type Vector4,
} from "three";
import { fruitGeometry } from "./geometry";
import { KINDS } from "./kinds";
import { fruitMaterial } from "./material";

const WHOLE = 12;
const CUT = 20;

export interface Meshes {
  object: Group;
  begin(): void;
  /** `cuts` are the planes of a piece, none for a whole fruit. */
  add(kind: number, matrix: Matrix4, a?: Vector4, b?: Vector4): void;
  end(): void;
}

export function createMeshes(): Meshes {
  const object = new Group();
  const of = KINDS.map((kind) => {
    const geometry = fruitGeometry(kind);
    const whole = new InstancedMesh(geometry, fruitMaterial(kind, "whole"), WHOLE);
    // The same shape again, with the planes of each piece alongside.
    const cutGeometry = geometry.clone();
    const planes = [0, 1].map((i) => {
      const attribute = new InstancedBufferAttribute(new Float32Array(CUT * 4), 4).setUsage(
        DynamicDrawUsage,
      );
      cutGeometry.setAttribute(i === 0 ? "cutA" : "cutB", attribute);
      return attribute;
    });
    const cut = new InstancedMesh(cutGeometry, fruitMaterial(kind, "cut"), CUT);
    for (const mesh of [whole, cut]) {
      mesh.instanceMatrix.setUsage(DynamicDrawUsage);
      mesh.frustumCulled = false;
      mesh.count = 0;
      mesh.visible = false;
      object.add(mesh);
    }
    return { whole, cut, a: planes[0]!, b: planes[1]! };
  });

  return {
    object,
    begin() {
      for (const { whole, cut } of of) whole.count = cut.count = 0;
    },
    add(kind, matrix, a, b) {
      const set = of[kind]!;
      const mesh = a ? set.cut : set.whole;
      if (mesh.count >= (a ? CUT : WHOLE)) return;
      if (a && b) {
        set.a.setXYZW(mesh.count, a.x, a.y, a.z, a.w);
        set.b.setXYZW(mesh.count, b.x, b.y, b.z, b.w);
      }
      mesh.setMatrixAt(mesh.count++, matrix);
    },
    end() {
      for (const { whole, cut, a, b } of of) {
        for (const mesh of [whole, cut]) {
          mesh.visible = mesh.count > 0;
          if (mesh.visible) mesh.instanceMatrix.needsUpdate = true;
        }
        if (cut.visible) a.needsUpdate = b.needsUpdate = true;
      }
    },
  };
}
