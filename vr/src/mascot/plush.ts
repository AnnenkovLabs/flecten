import {
  Box3,
  type BufferGeometry,
  Group,
  InstancedBufferGeometry,
  Mesh,
  Vector2,
  Vector3,
  Vector4,
} from "three";
import { CHARACTERS, type Character, type MascotShape } from "./characters";
import { type FaceUniforms, type PlushLight, plushDepth, plushMaterial } from "./material";
import { surfaceNets } from "./mesher";
import { createSkeleton, handOf, type Skeleton, weigh } from "./rig";
import { bodyOf } from "./sdf";

export interface Plush {
  /** Stands on its own base: move, turn and squash this. */
  pivot: Group;
  /** Body units; `deform` points live here. */
  body: Group;
  skeleton: Skeleton;
  face: FaceUniforms;
  /** Metres per body unit. */
  scale: number;
  height: number;
  hand(side: 1 | -1, out: Vector3): Vector3;
  mouth(out: Vector3): Vector3;
}

const meshes = new Map<string, BufferGeometry>();

/** Meshing takes a few milliseconds, so it happens once per shape and size. */
export function geometryOf(shape: MascotShape, cell: number): BufferGeometry {
  const key = `${shape}/${cell}`;
  let geometry = meshes.get(key);
  if (!geometry) {
    const character: Character = CHARACTERS[shape];
    geometry = surfaceNets(bodyOf(character), cell, character.stuffed ? 0.07 : undefined);
    weigh(geometry, character);
    geometry.computeBoundingBox();
    geometry.computeBoundingSphere();
    // Room for the arms and hops the sphere of the rest pose does not know about.
    geometry.boundingSphere!.radius *= 1.3;
    meshes.set(key, geometry);
  }
  return geometry;
}

function pile(source: BufferGeometry, shells: number): InstancedBufferGeometry {
  const geometry = new InstancedBufferGeometry();
  geometry.setIndex(source.getIndex());
  for (const [name, attribute] of Object.entries(source.attributes))
    geometry.setAttribute(name, attribute);
  geometry.instanceCount = shells;
  geometry.boundingSphere = source.boundingSphere;
  return geometry;
}

export function createPlush(
  shape: MascotShape,
  height: number,
  light: PlushLight,
  detail: { cell: number; shells: number },
): Plush {
  const character = CHARACTERS[shape];
  const source = geometryOf(shape, detail.cell);
  const bounds = source.boundingBox ?? new Box3();
  const scale = height / (bounds.max.y - bounds.min.y);
  const skeleton = createSkeleton(character, bounds.min.y, bounds.max.y - bounds.min.y);
  const [faceY, gap] = character.face;
  const face: FaceUniforms = {
    face: { value: new Vector3(faceY, gap, faceY - 0.215) },
    look: { value: new Vector2() },
    lids: { value: new Vector2() },
    brows: { value: new Vector2() },
    mouth: { value: new Vector4(0, 0.5, 0, 0) },
    blush: { value: 0 },
  };
  const core = new Mesh(source, plushMaterial(character, skeleton, face, light, 0, 0));
  core.castShadow = true;
  core.customDepthMaterial = plushDepth(skeleton);
  const body = new Group();
  body.position.y = -bounds.min.y;
  body.add(core);
  // Four millimetres of pile, in body units.
  if (detail.shells > 0) {
    body.add(
      new Mesh(
        pile(source, detail.shells),
        plushMaterial(
          character,
          skeleton,
          face,
          light,
          0.0042 / Math.max(scale, 0.12),
          detail.shells,
        ),
      ),
    );
  }
  const pivot = new Group();
  pivot.add(body);
  pivot.scale.setScalar(scale);
  const tip = handOf(character);
  const front = bodyOf(character);
  let z = 1.2;
  for (let step = 0; step < 32; step++) z -= Math.max(0, front(0, faceY - 0.215, z)) * 0.9;
  return {
    pivot,
    body,
    skeleton,
    face,
    scale,
    height,
    hand: (side, out) => skeleton.deform(out.set(tip.x * side, tip.y, tip.z), side),
    mouth: (out) => skeleton.deform(out.set(0, faceY - 0.215, z)),
  };
}
