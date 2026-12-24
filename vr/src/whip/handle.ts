import {
  BufferAttribute,
  type BufferGeometry,
  Color,
  LatheGeometry,
  Mesh,
  ShaderMaterial,
  TorusGeometry,
  Vector2,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { woodTexture } from "../games/material";
import { TURNED_FRAGMENT, TURNED_VERTEX } from "./shaders";
import type { Pose } from "./sim";
import { lights } from "./skin";
import { HANDLE } from "./specs";

/** The turned profile as radius and place along the handle, butt first. */
const PROFILE: ReadonlyArray<readonly [number, number]> = [
  [0, 0],
  [0.0095, 0.0006],
  [0.0158, 0.0045],
  [0.0178, 0.0105],
  [0.0166, 0.0165],
  [0.012, 0.0205],
  [0.0116, 0.0235],
  // Carved rings.
  [0.0142, 0.027],
  [0.0118, 0.0305],
  [0.0146, 0.034],
  [0.012, 0.0375],
  [0.0138, 0.046],
  [0.0152, 0.062],
  [0.0154, 0.074],
  [0.0142, 0.094],
  [0.0126, 0.108],
  [0.0142, 0.112],
  [0.0118, 0.1155],
  [0.0142, 0.119],
  [0.0118, 0.1225],
  [0.0132, 0.127],
  [0.0128, 0.139],
  // Brass collar.
  [0.0126, 0.1415],
  [0.0164, 0.144],
  [0.0168, 0.149],
  [0.0146, 0.1515],
  [0.0146, 0.1615],
  [0.0166, 0.164],
  [0.0162, 0.169],
  [0.012, 0.171],
  [0.006, HANDLE + 0.001],
];
const BRASS = 0.141;

function painted(
  geometry: BufferGeometry,
  tone: (y: number, radius: number) => [Color, number],
): BufferGeometry {
  const position = geometry.getAttribute("position");
  const color = new Float32Array(position.count * 3);
  const gloss = new Float32Array(position.count);
  for (let i = 0; i < position.count; i++) {
    const [hex, shine] = tone(position.getY(i), Math.hypot(position.getX(i), position.getZ(i)));
    color.set([hex.r, hex.g, hex.b], i * 3);
    gloss[i] = shine;
  }
  geometry.setAttribute("color", new BufferAttribute(color, 3));
  geometry.setAttribute("gloss", new BufferAttribute(gloss, 1));
  return geometry;
}

export function createHandle(): { mesh: Mesh; place(pose: Pose): void } {
  const walnut = new Color(0x6b3a1f),
    groove = new Color(0x2c150b),
    brass = new Color(0xd09a42),
    thread = new Color(0xc8862c);
  const turned = painted(
    new LatheGeometry(
      PROFILE.map(([r, y]) => new Vector2(r, y)),
      28,
    ),
    (y, radius) => (y >= BRASS ? [brass, 1] : [y > 0.022 && radius < 0.0122 ? groove : walnut, 0]),
  );
  // Amber thread wound where the grip begins and ends.
  const wraps = [0.0425, 0.0448, 0.0997, 0.102].map((y) =>
    painted(
      new TorusGeometry(y < 0.07 ? 0.0138 : 0.0138, 0.00115, 6, 28)
        .rotateX(Math.PI / 2)
        .translate(0, y, 0),
      () => [thread, 0],
    ),
  );
  const geometry = mergeGeometries([turned, ...wraps])!.rotateX(Math.PI / 2);
  const material = new ShaderMaterial({
    uniforms: { grain: { value: woodTexture() }, ...lights() },
    vertexShader: TURNED_VERTEX,
    fragmentShader: TURNED_FRAGMENT,
    vertexColors: true,
  });
  const mesh = new Mesh(geometry, material);
  mesh.matrixAutoUpdate = false;
  mesh.frustumCulled = false;
  return {
    mesh,
    place(pose) {
      const { x, y, z, ax, ay, az, sx, sy, sz } = pose;
      // Columns: across, the third direction, along.
      mesh.matrix.set(
        sx,
        ay * sz - az * sy,
        ax,
        x,
        sy,
        az * sx - ax * sz,
        ay,
        y,
        sz,
        ax * sy - ay * sx,
        az,
        z,
        0,
        0,
        0,
        1,
      );
      mesh.matrixWorldNeedsUpdate = true;
    },
  };
}
