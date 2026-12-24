import * as THREE from "three";
import type { MeshKind } from "./protocol";
import type { MaterialData } from "./validate";

type Coloured =
  | THREE.MeshLambertMaterial
  | THREE.MeshStandardMaterial
  | THREE.MeshBasicMaterial
  | THREE.LineBasicMaterial
  | THREE.PointsMaterial;

function typeFor(kind: MeshKind, data: MaterialData) {
  if (kind === "points") return THREE.PointsMaterial;
  if (kind === "line" || kind === "segments" || kind === "loop") return THREE.LineBasicMaterial;
  if (data.wireframe) return THREE.MeshBasicMaterial;
  // Lambert is matte and far cheaper on Quest; the PBR material is used only when shine was asked for.
  return data.roughness < 0.6 || data.metalness > 0
    ? THREE.MeshStandardMaterial
    : THREE.MeshLambertMaterial;
}

/** Returns `current` updated in place when its shader still fits, so colour animation never rebuilds materials. */
export function materialFor(
  kind: MeshKind,
  data: MaterialData,
  vertexColors: boolean,
  current?: THREE.Material,
): THREE.Material {
  const Type = typeFor(kind, data);
  const transparent = data.opacity < 1;
  const reusable =
    current?.constructor === (Type as Function) &&
    current.side === data.side &&
    current.transparent === transparent &&
    current.vertexColors === vertexColors;
  const material = (
    reusable
      ? current
      : new Type({ side: data.side, transparent, vertexColors, depthWrite: !transparent })
  ) as Coloured;
  material.color.setRGB(data.color[0]!, data.color[1]!, data.color[2]!);
  material.opacity = data.opacity;
  if ("emissive" in material)
    material.emissive.setRGB(data.emissive[0]!, data.emissive[1]!, data.emissive[2]!);
  if (material instanceof THREE.MeshStandardMaterial) {
    // No environment map in the room, so a fully metallic surface would render black.
    material.roughness = Math.max(0.25, data.roughness);
    material.metalness = Math.min(0.5, data.metalness);
  }
  if (material instanceof THREE.PointsMaterial) material.size = data.size;
  if (material instanceof THREE.MeshBasicMaterial) material.wireframe = data.wireframe;
  if (!reusable) current?.dispose();
  return material;
}
