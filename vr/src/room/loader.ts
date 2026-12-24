import {
  BufferAttribute,
  LinearFilter,
  LinearMipmapLinearFilter,
  NoColorSpace,
  Texture,
} from "three";
import type { Static } from "./builder";
import type { RoomLight } from "./material";

async function bytes(name: string): Promise<Response> {
  const response = await fetch(`${import.meta.env.BASE_URL}${name}`);
  if (!response.ok) throw new Error(`${name}: ${response.status}`);
  return response;
}

async function lightmap(name: string): Promise<Texture> {
  const image = await createImageBitmap(await (await bytes(name)).blob(), {
    colorSpaceConversion: "none",
    premultiplyAlpha: "none",
  });
  const texture = new Texture(image);
  texture.flipY = false;
  texture.colorSpace = NoColorSpace;
  texture.magFilter = LinearFilter;
  texture.minFilter = LinearMipmapLinearFilter;
  texture.anisotropy = 8;
  texture.needsUpdate = true;
  return texture;
}

/** The two light layers and the light's direction: textures for the big surfaces, bytes per vertex for the props. */
export async function loadBake(statics: Static[], light: RoomLight, prefix = ""): Promise<void> {
  const [a, b, dir, response] = await Promise.all([
    lightmap(`${prefix}light-a.png`),
    lightmap(`${prefix}light-b.png`),
    lightmap(`${prefix}light-dir.png`),
    bytes(`${prefix}bake.bin`),
  ]);
  light.mapA.value = a;
  light.mapB.value = b;
  light.mapDir.value = dir;
  const buffer = await response.arrayBuffer();
  const meshes = statics.filter((part) => !part.lit && !part.ghost);
  const total = meshes.reduce((sum, part) => sum + part.geometry.getAttribute("position").count, 0);
  const atlas = statics
    .filter((part) => part.lit && !part.ghost)
    .reduce((sum, part) => sum + part.geometry.getAttribute("position").count, 0);
  const [vertices, lit] = new Uint32Array(buffer, 0, 2);
  if (vertices !== total || lit !== atlas || buffer.byteLength !== 8 + total * 6) {
    throw new Error(`the ${prefix}bake does not match, run \`bun vr/scripts/bake.ts\``);
  }
  let at = 8;
  for (const { geometry } of meshes) {
    const count = geometry.getAttribute("position").count;
    for (const name of ["lightA", "lightB"]) {
      geometry.setAttribute(
        name,
        new BufferAttribute(new Uint8Array(buffer, at, count * 3), 3, true),
      );
      at += count * 3;
    }
  }
}
