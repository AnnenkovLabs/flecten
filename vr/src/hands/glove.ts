// One knitted glove per side: the sewn surface and cuff, skinned to the 25 joints. One draw call each.
import {
  Bone,
  type BufferGeometry,
  Matrix4,
  Quaternion,
  Skeleton,
  SkinnedMesh,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { cuffGeometry } from "./cuff";
import { knitMaterial } from "./knit";
import { CHILD, type Pose, REST } from "./rig";
import { gloveSurface } from "./surface";

const WOOL = 0xc9b6e8;
const CUFF = 0xa085da;
const SLEEVE = 0x46356a;

/** The same hand in the other side of a mirror: x turned over, triangles wound back. */
function mirrored(right: BufferGeometry): BufferGeometry {
  const left = right.clone();
  for (const name of ["position", "normal"]) {
    const attribute = left.getAttribute(name);
    for (let i = 0; i < attribute.count; i++) attribute.setX(i, -attribute.getX(i));
  }
  const index = left.getIndex()!.array;
  for (let i = 0; i < index.length; i += 3) {
    const second = index[i + 1]!;
    index[i + 1] = index[i + 2]!;
    index[i + 2] = second;
  }
  return left;
}

export interface Glove {
  mesh: SkinnedMesh;
  /** Puts every joint where the pose has it, in world space. `size` thickens or slims the whole hand. */
  set(pose: Pose, size?: number): void;
}

const along = new Vector3();
const across = new Vector3();
const back = new Vector3();
const basis = new Matrix4();
const turn = new Quaternion();
const scale = new Vector3();

/** The frame of a WebXR joint: -z towards `next`, +y as near `up` as that allows. */
function frame(at: Vector3, next: Vector3, up: Vector3, out: Quaternion): number {
  along.subVectors(at, next);
  const length = along.length();
  along.divideScalar(length || 1);
  across.crossVectors(up, along).normalize();
  back.crossVectors(along, across);
  out.setFromRotationMatrix(basis.makeBasis(across, back, along));
  return length;
}

export function createGloves(): [Glove, Glove] {
  const right = mergeGeometries([gloveSurface(WOOL), cuffGeometry(CUFF, SLEEVE)])!;
  const material = knitMaterial();
  const forward = new Vector3();
  const build = (geometry: BufferGeometry, mirror: number): Glove => {
    const mesh = new SkinnedMesh(geometry, material);
    mesh.frustumCulled = false;
    const bones = Array.from({ length: 25 }, () => {
      const bone = new Bone();
      bone.matrixWorldAutoUpdate = false;
      return bone;
    });
    const at = new Vector3();
    const next = new Vector3();
    const up = new Vector3();
    const flip = (from: Vector3, out: Vector3) => out.set(from.x * mirror, from.y, from.z);
    const lengths: number[] = [];
    const inverses = bones.map((_, i) => {
      flip(REST.at[i]!, at);
      const child = CHILD[i];
      if (child === undefined) next.copy(at).z -= 1;
      else flip(REST.at[child]!, next);
      lengths[i] = frame(at, next, flip(REST.up[i]!, up), turn);
      return new Matrix4().compose(at, turn, scale.setScalar(1)).invert();
    });
    mesh.bind(new Skeleton(bones, inverses), new Matrix4());
    return {
      mesh,
      set(pose, size = 1) {
        for (let i = 0; i < 25; i++) {
          const child = CHILD[i];
          const from = pose.at[i]!;
          // The wrist looks along the forearm, a tip goes on the way its bone came.
          if (child !== undefined) forward.copy(pose.at[child]!);
          else if (i === 0) forward.copy(from).add(pose.fore);
          else
            forward
              .copy(from)
              .multiplyScalar(2)
              .sub(pose.at[i - 1]!);
          const length = frame(from, forward, pose.up[i]!, turn);
          scale.set(size, size, child === undefined ? size : length / lengths[i]!);
          bones[i]!.matrixWorld.compose(from, turn, scale);
        }
      },
    };
  };
  return [build(mirrored(right), -1), build(right, 1)];
}
