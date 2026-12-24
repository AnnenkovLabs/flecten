// Snow-laden firs in layers down the slope: black shapes with a thin rim of whatever lights them.
import {
  BufferGeometry,
  Color,
  Float32BufferAttribute,
  InstancedMesh,
  Object3D,
  ShaderMaterial,
} from "three";
import { seeded } from "../../room/geometry";
import { FINISH } from "../../room/glsl";
import { ground, MOUND } from "./land";
import { GLSL, type Shared } from "./shared";

const POINTS = 7;

/** A fir one metre tall: four jagged skirts, snow on their upper sides, dark underneath. */
function fir(): BufferGeometry {
  const random = seeded(5);
  const position: number[] = [];
  const colour: number[] = [];
  const index: number[] = [];
  const snow = new Color(0xaebfe6);
  const needle = new Color(0x173338);
  const deep = new Color(0x0b1a26);
  const add = (x: number, y: number, z: number, tone: Color): number => {
    position.push(x, y, z);
    colour.push(tone.r, tone.g, tone.b);
    return position.length / 3 - 1;
  };
  for (const [top, rim, radius] of [
    [0.56, 0.16, 0.3],
    [0.72, 0.36, 0.245],
    [0.87, 0.55, 0.19],
    [1, 0.73, 0.13],
  ] as const) {
    const apex = add(0, top, 0, deep);
    const mid: number[] = [];
    const out: number[] = [];
    for (let i = 0; i < POINTS * 2; i++) {
      const tip = i % 2 === 0;
      const a = (i / (POINTS * 2)) * Math.PI * 2 + top * 7;
      const r = radius * (tip ? 1 + random() * 0.16 : 0.66);
      const y = rim + (tip ? -0.025 - random() * 0.03 : 0.03);
      // Snow lies on the upper side of each skirt; its fringe is dark needles.
      mid.push(add(Math.cos(a) * r * 0.66, y + (top - y) * 0.34, Math.sin(a) * r * 0.66, snow));
      out.push(add(Math.cos(a) * r, y, Math.sin(a) * r, needle));
    }
    for (let i = 0; i < POINTS * 2; i++) {
      const j = (i + 1) % (POINTS * 2);
      index.push(apex, mid[j]!, mid[i]!, mid[i]!, mid[j]!, out[j]!, mid[i]!, out[j]!, out[i]!);
    }
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
  geometry.setAttribute("color", new Float32BufferAttribute(colour, 3));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  return geometry;
}

interface Tree {
  x: number;
  z: number;
  height: number;
}

/** Rows that frame the track, then loose groups further down. None hides the teammate or the village. */
function forest(): Tree[] {
  const random = seeded(77);
  const trees: Tree[] = [];
  const free = (x: number, z: number, gap: number): boolean =>
    Math.hypot(x - MOUND.x, z - MOUND.z) > 2.6 &&
    trees.every((t) => Math.hypot(t.x - x, t.z - z) > gap);
  for (const side of [-1, 1]) {
    for (let z = -5.5; z > -72; z -= 4.6 + random() * 2.6) {
      const x = side * (3.5 + random() * 1.6);
      trees.push({ x, z, height: 1.8 + random() * 1.7 });
    }
  }
  trees.push({ x: -3.6, z: -2.2, height: 2.7 });
  trees.push({ x: 4.4, z: -3.4, height: 3.1 });
  for (let tries = 0; tries < 900 && trees.length < 112; tries++) {
    const x = (random() - 0.5) * 62;
    const z = 22 - random() * 92;
    if (Math.abs(x) < 4.5 && z < 4) continue;
    if (Math.hypot(x, z) < 6 || !free(x, z, 2.4)) continue;
    trees.push({ x, z, height: 2 + random() * 2.8 });
  }
  return trees;
}

export function createFirs(shared: Shared): InstancedMesh {
  const material = new ShaderMaterial({
    uniforms: { ...shared },
    vertexColors: true,
    side: 2,
    vertexShader: /* glsl */ `
      uniform vec3 wash[2];
      varying vec3 vColor, vWorld;
      void main() {
        vec4 world = modelMatrix * instanceMatrix * vec4(position, 1.0);
        vec3 n = normalize(mat3(instanceMatrix) * normal);
        vec3 eye = normalize(cameraPosition - world.xyz);
        float rim = smoothstep(0.55, 1.0, 1.0 - abs(dot(n, eye)));
        vec3 lamps = wash[world.x > 0.0 ? 1 : 0];
        vColor = color * (vec3(0.014, 0.022, 0.05) + max(n.y, 0.0) * lamps * 0.35) + rim * (vec3(0.002, 0.005, 0.014) + lamps * 0.28);
        vWorld = world.xyz;
        gl_Position = projectionMatrix * viewMatrix * world;
      }`,
    fragmentShader: /* glsl */ `
      uniform float light;
      varying vec3 vColor, vWorld;
      ${GLSL}
      void main() {
        gl_FragColor = vec4(misted(vColor, distance(vWorld, cameraPosition)) * light, 1.0);
        ${FINISH}
      }`,
  });
  const trees = forest();
  const object = new InstancedMesh(fir(), material, trees.length);
  object.frustumCulled = false;
  const dummy = new Object3D();
  trees.forEach((tree, i) => {
    dummy.position.set(tree.x, ground(tree.x, tree.z) - 0.15, tree.z);
    dummy.rotation.y = i * 2.4;
    dummy.scale.set(tree.height, tree.height, tree.height);
    dummy.updateMatrix();
    object.setMatrixAt(i, dummy.matrix);
  });
  return object;
}
