/** The still things of a place as meshes, lit by its own bake. */
import { DirectionalLight, Group, HemisphereLight, Mesh } from "three";
import { loadBake } from "../room/loader";
import { createRoomMaterials } from "../room/material";
import { PLACES } from "./statics";

export function createShell(name: "hall" | "library") {
  const { statics } = PLACES[name].build();
  const materials = createRoomMaterials();
  const group = new Group();
  /** Door leaves and wreaths, by their part name. */
  const loose = new Map<string, Mesh>();
  for (const part of statics) {
    if (part.ghost) continue;
    const mesh = new Mesh(part.geometry, part.lit ? materials.lit[part.surface] : materials.vertex);
    mesh.matrixAutoUpdate = false;
    if (part.loose) loose.set(part.group, mesh);
    else group.add(mesh);
  }
  // Only the hands are lit by these: everything that stands here is baked.
  const front = new DirectionalLight(0xffd9bd, 1.1);
  front.position.set(0.4, 1.6, 2);
  group.add(front, new HemisphereLight(0xd9b8c8, 0x3a2418, 0.9));
  const { light } = materials;
  return {
    group,
    loose,
    light,
    ready: loadBake(statics, light, `${name}-`),
  };
}
export type Shell = ReturnType<typeof createShell>;
