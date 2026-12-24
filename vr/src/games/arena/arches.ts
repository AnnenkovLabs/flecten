// Big wooden arches over the track, edged with light. They never come closer: they only turn and shine.
import {
  AdditiveBlending,
  BoxGeometry,
  type BufferGeometry,
  Float32BufferAttribute,
  Group,
  InstancedMesh,
  PlaneGeometry,
  ShaderMaterial,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { FINISH } from "../../room/glsl";
import { ARCHES } from "./layout";
import { GLSL, type Shared } from "./shared";

const STEP = ARCHES.span / ARCHES.sides;
/** Metres from the middle of the ring to the middle of a beam, and the beam's length. */
const INNER = ARCHES.radius * Math.cos(STEP / 2);
const LONG = 2 * ARCHES.radius * Math.sin(STEP / 2);

/** Snow lying on a beam: a flat box with a lumpy top, thinning to its ends. */
function drift(side: number): BufferGeometry {
  const snow = new BoxGeometry(LONG * 0.96, 0.07, 0.24, 10, 1, 1);
  const points = snow.getAttribute("position");
  for (let i = 0; i < points.count; i++) {
    if (points.getY(i) < 0) continue;
    const x = points.getX(i);
    const thin = 1 - (2 * x) ** 2 / LONG ** 2;
    const lumps = 0.03 * Math.sin(x * 11 + side * 2) + 0.018 * Math.sin(x * 29 + side);
    points.setY(i, -0.03 + (0.085 + lumps) * thin);
  }
  snow.computeVertexNormals();
  return snow;
}

/**
 * One piece for each side of the ring. `part` tells wood (0) from light (1) and snow (2); `spot` is metres
 * along the beam and across it, from its middle.
 */
function ring(
  pieces: (side: number, up: number) => Array<[BufferGeometry, number]>,
): BufferGeometry {
  const all: BufferGeometry[] = [];
  for (let side = 0; side < ARCHES.sides; side++) {
    const angle = (side - (ARCHES.sides - 1) / 2) * STEP;
    for (const [piece, part] of pieces(side, Math.cos(angle))) {
      const points = piece.getAttribute("position");
      const spot: number[] = [];
      for (let i = 0; i < points.count; i++) spot.push(points.getX(i), points.getY(i) - INNER);
      piece.setAttribute("spot", new Float32BufferAttribute(spot, 2));
      piece.setAttribute("part", new Float32BufferAttribute(new Array(points.count).fill(part), 1));
      all.push(piece.rotateZ(angle));
    }
  }
  return mergeGeometries(all)!;
}

/** A timber beam with a groove along its face for the light, and snow on whichever side looks up. */
function beam(side: number, up: number): Array<[BufferGeometry, number]> {
  const wood = (high: number, deep: number, out: number, z: number): [BufferGeometry, number] => [
    new BoxGeometry(LONG + 0.08, high, deep).translate(0, INNER + out, z),
    0,
  ];
  const pieces: Array<[BufferGeometry, number]> = [
    wood(0.27, 0.12, 0, -0.06),
    wood(0.09, 0.12, 0.09, 0.06),
    wood(0.09, 0.12, -0.09, 0.06),
    [new BoxGeometry(LONG - 0.02, 0.08, 0.02).translate(0, INNER, 0.02), 1],
  ];
  // Beams that stand upright keep no snow.
  if (Math.abs(up) > 0.3)
    pieces.push([drift(side).translate(0, INNER + Math.sign(up) * 0.15, 0), 2]);
  return pieces;
}

const PLACE = /* glsl */ `
  uniform float arch[${ARCHES.count}];
  uniform float turn[${ARCHES.count}];
  uniform float light;
  uniform vec3 tone;
  varying float vLevel;
  vec4 placed(vec3 p) {
    float a = turn[gl_InstanceID];
    p.xy = mat2(cos(a), -sin(a), sin(a), cos(a)) * p.xy;
    p.y += ${ARCHES.y.toFixed(2)};
    p.z += ${ARCHES.first.toFixed(2)} - float(gl_InstanceID) * ${ARCHES.every.toFixed(2)};
    vLevel = arch[gl_InstanceID];
    return modelMatrix * vec4(p, 1.0);
  }
`;

export function createArches(shared: Shared): Group {
  const solid = new ShaderMaterial({
    uniforms: { ...shared },
    vertexShader: /* glsl */ `
      attribute float part;
      attribute vec2 spot;
      ${PLACE}
      varying float vPart, vDistance, vCarved;
      varying vec2 vSpot;
      varying vec3 vNormal;
      void main() {
        vec4 world = placed(position);
        vPart = part;
        vSpot = spot;
        // Only the three nearest show their carving.
        vCarved = gl_InstanceID < 3 ? 1.0 : 0.0;
        vNormal = normalize(mat3(modelMatrix) * normal);
        vDistance = distance(world.xyz, cameraPosition);
        gl_Position = projectionMatrix * viewMatrix * world;
      }`,
    fragmentShader: /* glsl */ `
      uniform float light;
      uniform vec3 tone;
      varying float vLevel, vPart, vDistance, vCarved;
      varying vec2 vSpot;
      varying vec3 vNormal;
      ${GLSL}
      void main() {
        vec3 c;
        if (vPart > 1.5) {
          c = vec3(0.075, 0.105, 0.19) * (0.45 + 0.55 * max(vNormal.y, 0.0)) + tone * vLevel * 0.12;
          c = misted(c, vDistance);
        } else if (vPart > 0.5) {
          c = tone * (0.05 + vLevel * 1.5) + vec3(max(0.0, vLevel - 0.6) * 0.5);
          c *= exp(-max(vDistance - 25.0, 0.0) * 0.018);
        } else {
          // Dark timber; light spills out of the groove onto its lips.
          float grain = sin(vSpot.y * 210.0 + sin(vSpot.x * 6.0) * 2.5 + sin(vSpot.x * 17.0));
          c = vec3(0.02, 0.0105, 0.0065) * (1.0 + 0.45 * grain * vCarved) * (1.0 + 0.7 * max(vNormal.y, 0.0));
          // Carved: a chain of notches along each lip, one side of every cut catching light.
          float lip = smoothstep(0.052, 0.062, abs(vSpot.y)) * (1.0 - smoothstep(0.112, 0.122, abs(vSpot.y)));
          float cut = fract(vSpot.x * 4.5 + abs(vSpot.y) * 6.0) - 0.5;
          float notch = (1.0 - smoothstep(0.1, 0.16, abs(cut))) * lip * vCarved;
          c *= 1.0 - 0.8 * notch;
          c += vec3(0.05, 0.03, 0.02) * (1.0 - smoothstep(0.02, 0.07, abs(cut - 0.19))) * lip * vCarved;
          c += tone * (0.01 + vLevel * 0.2) * exp(-max(abs(vSpot.y) - 0.045, 0.0) * 45.0) * step(abs(vSpot.y), 0.1);
          c = misted(c, vDistance);
        }
        gl_FragColor = vec4(c * light, 1.0);
        ${FINISH}
      }`,
  });
  const halo = new ShaderMaterial({
    uniforms: { ...shared },
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      ${PLACE}
      varying float vAcross, vDistance;
      void main() {
        vec4 world = placed(position);
        vAcross = uv.y * 2.0 - 1.0;
        vDistance = distance(world.xyz, cameraPosition);
        gl_Position = vLevel > 0.02 ? projectionMatrix * viewMatrix * world : vec4(2.0, 2.0, 2.0, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform vec3 tone;
      varying float vLevel, vAcross, vDistance;
      ${GLSL}
      void main() {
        float edge = max(0.0, 1.0 - abs(vAcross));
        float a = edge * edge * edge * min(vLevel, 1.3) * 0.65 * exp(-max(vDistance - 25.0, 0.0) * 0.02);
        gl_FragColor = vec4(tone, a);
        ${FINISH}
      }`,
  });
  const object = new Group();
  for (const [geometry, material] of [
    [ring(beam), solid],
    [ring(() => [[new PlaneGeometry(LONG, 1.25).translate(0, INNER, 0.13), 1]]), halo],
  ] as const) {
    const mesh = new InstancedMesh(geometry, material, ARCHES.count);
    mesh.frustumCulled = false;
    object.add(mesh);
  }
  return object;
}
