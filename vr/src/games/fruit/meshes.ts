// Every fruit of a kind in one draw, whole ones and pieces alike, each with its two cutting planes.
import {
  DynamicDrawUsage,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  type Matrix4,
  Vector4,
} from "three";
import { fruitGeometry } from "./geometry";
import { KINDS } from "./kinds";
import { fruitMaterial } from "./material";

/** Whole fruit and halves of one kind in the air at once. */
const MOST = 32;
/** A plane nothing lies beyond: a whole fruit is a piece that has not been cut. */
const WHOLE = new Vector4(0, 0, 0, 1);

export interface Meshes {
  object: Group;
  begin(): void;
  /** `a` and `b` are the planes of a piece, none for a whole fruit. */
  add(kind: number, matrix: Matrix4, a?: Vector4, b?: Vector4): void;
  end(): void;
}

export function createMeshes(): Meshes {
  const object = new Group();
  const of = KINDS.map((kind) => {
    const geometry = fruitGeometry(kind);
    const planes = ["cutA", "cutB"].map((name) => {
      const attribute = new InstancedBufferAttribute(new Float32Array(MOST * 4), 4).setUsage(
        DynamicDrawUsage,
      );
      geometry.setAttribute(name, attribute);
      return attribute;
    });
    const mesh = new InstancedMesh(geometry, fruitMaterial(kind, "cut"), MOST);
    mesh.instanceMatrix.setUsage(DynamicDrawUsage);
    mesh.frustumCulled = false;
    mesh.count = 0;
    mesh.visible = false;
    object.add(mesh);
    return { mesh, a: planes[0]!, b: planes[1]! };
  });

  return {
    object,
    begin() {
      for (const { mesh } of of) mesh.count = 0;
    },
    add(kind, matrix, a = WHOLE, b = WHOLE) {
      const { mesh, a: first, b: second } = of[kind]!;
      if (mesh.count >= MOST) return;
      first.setXYZW(mesh.count, a.x, a.y, a.z, a.w);
      second.setXYZW(mesh.count, b.x, b.y, b.z, b.w);
      mesh.setMatrixAt(mesh.count++, matrix);
    },
    end() {
      for (const { mesh, a, b } of of) {
        mesh.visible = mesh.count > 0;
        if (mesh.visible) mesh.instanceMatrix.needsUpdate = a.needsUpdate = b.needsUpdate = true;
      }
    },
  };
}
