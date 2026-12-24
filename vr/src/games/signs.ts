// Embroidery hoops: the needlework that carries a number and a word.
import {
  CanvasTexture,
  CircleGeometry,
  type Color,
  Group,
  Mesh,
  MeshBasicMaterial,
  SphereGeometry,
  SRGBColorSpace,
  TorusGeometry,
} from "three";
import { createCloth } from "./embroidery";
import { WOOL, woolMaterial } from "./material";
import { join, part } from "./shapes";

function texture(canvas: HTMLCanvasElement): CanvasTexture {
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

export interface Hoop {
  object: Group;
  stitch(number: string, word: string, ring?: { done: number; of: number }, thread?: string): void;
}

/** A round piece of needlework in a wooden hoop, `radius` metres. Also the patch handed out at the end. */
export function createHoop(knit: CanvasTexture, radius: number, rim: Color): Hoop {
  const cloth = createCloth();
  const map = texture(cloth.canvas);
  const face = new Mesh(
    new CircleGeometry(radius, 48),
    new MeshBasicMaterial({ map, toneMapped: false }),
  );
  face.position.z = radius * 0.045;
  const stitches = Array.from({ length: 26 }, (_, i) => {
    const angle = (i / 26) * Math.PI * 2;
    return part(
      new SphereGeometry(1, 7, 5)
        .scale(radius * 0.085, radius * 0.028, radius * 0.028)
        .rotateZ(angle + 1.9)
        .translate(Math.cos(angle) * radius * 1.01, Math.sin(angle) * radius * 1.01, radius * 0.11),
      WOOL.cream,
    );
  });
  const frame = new Mesh(
    join([
      part(new TorusGeometry(radius * 1.02, radius * 0.095, 10, 48), rim),
      part(
        new CircleGeometry(radius * 1.02, 48).rotateY(Math.PI).translate(0, 0, -radius * 0.02),
        rim,
        0.7,
      ),
      ...stitches,
    ]),
    woolMaterial(knit, false, 0.18),
  );
  const object = new Group();
  object.add(frame, face);
  return {
    object,
    stitch(number, word, ring, thread) {
      cloth.stitch(number, word, ring, thread);
      map.needsUpdate = true;
    },
  };
}
