import {
  CanvasTexture,
  DataTexture,
  DoubleSide,
  FloatType,
  Mesh,
  NearestFilter,
  RepeatWrapping,
  RGBAFormat,
  ShaderMaterial,
  Vector3,
} from "three";
import { seeded } from "../games/random";
import { FIRE, LAMP } from "../room/layout";
import { STRAP_FRAGMENT, STRAP_VERTEX } from "./shaders";
import type { Pose } from "./sim";
import { LOOP_POINTS, NECK_POINTS, TAIL_POINTS, type Tail } from "./specs";
import { LOOP_STRAND, NECK_STRAND, type Strands } from "./strands";
import { strapGeometry } from "./strap-geometry";

export const lights = () => ({
  fire: { value: new Vector3(FIRE.x, FIRE.y, FIRE.z) },
  lamp: { value: new Vector3(LAMP.x, LAMP.y, LAMP.z) },
});

/** Suede fibres: short strokes, lighter and darker than the middle grey. */
function napTexture(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 256;
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  g.fillStyle = "#777777";
  g.fillRect(0, 0, 256, 256);
  const random = seeded(3);
  for (let i = 0; i < 5200; i++) {
    const x = random() * 256,
      y = random() * 256,
      a = (random() - 0.5) * 1.4;
    g.strokeStyle =
      random() < 0.5
        ? `rgba(255,255,255,${0.1 + random() * 0.3})`
        : `rgba(0,0,0,${0.12 + random() * 0.3})`;
    g.lineWidth = 0.7 + random() * 1.3;
    g.beginPath();
    g.moveTo(x, y);
    g.lineTo(x + Math.cos(a) * (2 + random() * 7), y + Math.sin(a) * (2 + random() * 7));
    g.stroke();
  }
  const map = new CanvasTexture(canvas);
  map.wrapS = map.wrapT = RepeatWrapping;
  map.anisotropy = 4;
  return map;
}

export interface Skin {
  mesh: Mesh;
  /** Hand the strands of this frame to the shader, with the handle's side as the straps' flat direction. */
  write(points: Float64Array, touch: Float64Array, strands: Strands, pose: Pose): void;
}

/** Every tail, the neck and the wrist loop in one draw call; the shader builds them round the points. */
export function createSkin(tails: readonly Tail[]): Skin {
  const width = TAIL_POINTS;
  const rows = tails.length + 2;
  const data = new Float32Array(width * rows * 2 * 4);
  const bones = new DataTexture(data, width, rows * 2, RGBAFormat, FloatType);
  bones.minFilter = bones.magFilter = NearestFilter;
  const across = new Vector3(1, 0, 0);
  const along = new Vector3(0, 0, -1);
  const material = new ShaderMaterial({
    uniforms: {
      bones: { value: bones },
      counts: { value: [TAIL_POINTS, NECK_POINTS, LOOP_POINTS] },
      across: { value: across },
      along: { value: along },
      nap: { value: napTexture() },
      ...lights(),
    },
    vertexShader: STRAP_VERTEX,
    fragmentShader: STRAP_FRAGMENT,
    vertexColors: true,
    side: DoubleSide,
  });
  const mesh = new Mesh(strapGeometry(tails), material);
  mesh.frustumCulled = false;

  /** One strand into two rows: its points, and the normal of what each lies on. */
  function strand(
    row: number,
    count: number,
    from: Float64Array,
    first: number,
    touch: Float64Array,
  ): void {
    let out = row * 2 * width * 4;
    let normal = out + width * 4;
    for (let i = 0, k = first * 3; i < count; i++, k += 3, out += 4, normal += 4) {
      data[out] = from[k]!;
      data[out + 1] = from[k + 1]!;
      data[out + 2] = from[k + 2]!;
      data[normal] = touch[k]!;
      data[normal + 1] = touch[k + 1]!;
      data[normal + 2] = touch[k + 2]!;
    }
  }

  return {
    mesh,
    write(points, touch, strands, pose) {
      for (let t = 0; t < tails.length; t++) strand(t, TAIL_POINTS, points, t * TAIL_POINTS, touch);
      strand(tails.length, NECK_POINTS, strands.at, strands.start[NECK_STRAND]!, strands.touch);
      strand(tails.length + 1, LOOP_POINTS, strands.at, strands.start[LOOP_STRAND]!, strands.touch);
      across.set(pose.sx, pose.sy, pose.sz);
      along.set(pose.ax, pose.ay, pose.az);
      bones.needsUpdate = true;
    },
  };
}
