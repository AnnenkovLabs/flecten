// The one thing not to cut: a black iron ball with a hissing fuse, ringed in a pulsing red warning.
import {
  BufferAttribute,
  type BufferGeometry,
  CatmullRomCurve3,
  CylinderGeometry,
  DynamicDrawUsage,
  InstancedMesh,
  type Matrix4,
  ShaderMaterial,
  SphereGeometry,
  TubeGeometry,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { FINISH } from "../../room/glsl";
import { LIGHT, LIGHT_GLSL } from "./light";

export const BOMB = 0.068;
/** In play it is 27 cm across, fuse and band and all. */
export const BOMB_GROW = 0.135 / BOMB;
/** Where the fuse burns, in the bomb's own space. */
export const FUSE = new Vector3(0.028, BOMB * 1.72, 0);
const COUNT = 4;

export interface Bombs {
  object: InstancedMesh;
  begin(): void;
  add(matrix: Matrix4): void;
  end(): void;
}

function shape(): BufferGeometry {
  const fuse = new CatmullRomCurve3([
    new Vector3(0, BOMB * 1.15, 0),
    new Vector3(0, BOMB * 1.45, 0),
    new Vector3(0.012, BOMB * 1.66, 0),
    FUSE,
  ]);
  const parts = [
    new SphereGeometry(BOMB, 24, 18),
    new CylinderGeometry(BOMB * 0.3, BOMB * 0.34, BOMB * 0.34, 14).translate(0, BOMB * 1.05, 0),
    new TubeGeometry(fuse, 10, 0.0055, 6),
  ];
  parts.forEach((part, i) => {
    part.deleteAttribute("uv");
    part.setAttribute(
      "piece",
      new BufferAttribute(new Float32Array(part.getAttribute("position").count).fill(i), 1),
    );
  });
  return mergeGeometries(parts)!;
}

export function createBombs(): Bombs {
  const mesh = new InstancedMesh(
    shape(),
    new ShaderMaterial({
      uniforms: { ...LIGHT },
      vertexShader: /* glsl */ `
        attribute float piece;
        varying vec3 vNormal, vWorld, vObj;
        varying float vPiece;
        void main() {
          vPiece = piece;
          vObj = position;
          mat4 world = modelMatrix * instanceMatrix;
          vec4 at = world * vec4(position, 1.0);
          vWorld = at.xyz;
          vNormal = mat3(world) * normal;
          gl_Position = projectionMatrix * viewMatrix * at;
        }`,
      fragmentShader: /* glsl */ `
        varying vec3 vNormal, vWorld, vObj;
        varying float vPiece;
        ${LIGHT_GLSL}
        void main() {
          vec3 n = normalize(vNormal), v = normalize(cameraPosition - vWorld);
          vec3 key = normalize(vec3(0.25, 0.7, 0.65));
          float edge = 1.0 - max(dot(n, v), 0.0);
          float beat = 0.5 + 0.5 * sin(time * 9.0);
          vec3 col = linear(20.0, 20.0, 26.0) * (0.5 + 1.4 * max(dot(n, key), 0.0));
          col += vec3(0.8, 0.85, 1.0) * pow(max(dot(n, normalize(key + v)), 0.0), 40.0) * 0.9;
          col += lanterns(vWorld, n) * pow(edge, 2.0) * 0.12;
          // A red warning that breathes round its rim and in a band.
          col += vec3(1.0, 0.05, 0.02) * (pow(edge, 2.5) * (0.6 + 1.2 * beat));
          if (vPiece < 0.5) col += vec3(0.9, 0.03, 0.02) * smoothstep(0.007, 0.004, abs(vObj.y)) * (0.35 + 0.65 * beat);
          if (vPiece > 1.5) col = linear(214.0, 170.0, 110.0) * (0.4 + 0.5 * max(dot(n, key), 0.0));
          else if (vPiece > 0.5) col += linear(120.0, 90.0, 60.0) * 0.5;
          gl_FragColor = vec4(col, 1.0);
          ${FINISH}
        }`,
    }),
    COUNT,
  );
  mesh.instanceMatrix.setUsage(DynamicDrawUsage);
  mesh.frustumCulled = false;
  mesh.visible = false;
  mesh.count = 0;
  return {
    object: mesh,
    begin() {
      mesh.count = 0;
    },
    add(matrix) {
      if (mesh.count < COUNT) mesh.setMatrixAt(mesh.count++, matrix);
    },
    end() {
      mesh.visible = mesh.count > 0;
      mesh.instanceMatrix.needsUpdate = mesh.visible;
    },
  };
}
