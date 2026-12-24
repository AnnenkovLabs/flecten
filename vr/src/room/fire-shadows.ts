/**
 * The shadows the fire throws that move with it: the tree on the right wall, the andirons on the floor, the
 * stool. The bake holds where they stand; these soft shapes over it lean and breathe with the flames.
 */
import {
  BufferAttribute,
  BufferGeometry,
  CustomBlending,
  Mesh,
  ShaderMaterial,
  SrcColorFactor,
  Vector3,
  ZeroFactor,
} from "three";
import { CORNER, FIRE, FIREPLACE, onHearth, SEAT, TREE } from "./layout";

interface Cast {
  /** Middle, half width and half height of the flat shape, as world vectors. */
  at: Vector3;
  across: Vector3;
  up: Vector3;
  /** 0 a round blot, 1 a fir, 2 a long tapering streak along `up`. */
  shape: number;
  /** How far it shifts when the flames lean. */
  sway: Vector3;
  dark: number;
}

function geometry(casts: Cast[]): BufferGeometry {
  const position: number[] = [];
  const uv: number[] = [];
  const sway: number[] = [];
  const kind: number[] = [];
  const index: number[] = [];
  casts.forEach((cast, i) => {
    for (const [x, y] of [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ] as const) {
      const p = cast.at.clone().addScaledVector(cast.across, x).addScaledVector(cast.up, y);
      position.push(p.x, p.y, p.z);
      uv.push(x, y);
      // The foot of a shadow stays with what casts it.
      sway.push(
        ...cast.sway
          .clone()
          .multiplyScalar(cast.shape === 0 ? 1 : (y + 1) / 2)
          .toArray(),
      );
      kind.push(cast.shape, cast.dark);
    }
    index.push(i * 4, i * 4 + 1, i * 4 + 2, i * 4, i * 4 + 2, i * 4 + 3);
  });
  const out = new BufferGeometry();
  out.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  out.setAttribute("uv", new BufferAttribute(new Float32Array(uv), 2));
  out.setAttribute("sway", new BufferAttribute(new Float32Array(sway), 3));
  out.setAttribute("kind", new BufferAttribute(new Float32Array(kind), 2));
  out.setIndex(index);
  return out;
}

const flat = (x: number, z: number): Vector3 => new Vector3(x - FIRE.x, 0, z - FIRE.z).normalize();

/** A shadow lying on the floor, running away from the fire from a foot at (x, z). */
function onFloor(
  x: number,
  z: number,
  length: number,
  half: number,
  dark: number,
  shape = 2,
): Cast {
  const away = flat(x, z);
  const side = new Vector3(-away.z, 0, away.x);
  return {
    at: new Vector3(x, 0.016, z).addScaledVector(away, length / 2),
    across: side.clone().multiplyScalar(-half),
    up: away.clone().multiplyScalar(length / 2),
    shape,
    dark,
    sway: side.multiplyScalar(0.05),
  };
}

export function createFireShadows(): {
  room: Mesh;
  side: Mesh;
  update(time: number, fire: number): void;
} {
  // Where the right wall stands beside the tree, and which way it runs: it is not square to the room.
  const run = new Vector3(
    CORNER.nearRight[0] - CORNER.farRight[0],
    0,
    CORNER.nearRight[1] - CORNER.farRight[1],
  ).normalize();
  const foot = new Vector3(CORNER.farRight[0], 1.02, CORNER.farRight[1])
    .addScaledVector(run, (TREE.z + 0.16 - CORNER.farRight[1]) / run.z)
    .add(new Vector3(-run.z, 0, run.x).multiplyScalar(0.012));
  const room: Cast[] = [
    {
      at: foot,
      across: run.clone().multiplyScalar(0.62),
      up: new Vector3(0, 0.95, 0),
      shape: 1,
      dark: 0.3,
      sway: run.clone().multiplyScalar(0.07).setY(0.03),
    },
    ...[-0.33, 0.33].map((dx) => {
      const [x, , z] = onHearth(dx, 0, FIREPLACE.depth + 0.33);
      return onFloor(x, z, 0.75, 0.085, 0.5);
    }),
  ];
  const side: Cast[] = [onFloor(SEAT.x + 0.05, SEAT.z + 0.08, 0.85, 0.24, 0.4, 0)];

  const uniforms = { gust: { value: 0 }, weight: { value: 1 } };
  const material = new ShaderMaterial({
    uniforms,
    transparent: true,
    depthWrite: false,
    blending: CustomBlending,
    blendSrc: ZeroFactor,
    blendDst: SrcColorFactor,
    polygonOffset: true,
    polygonOffsetFactor: -2,
    vertexShader: /* glsl */ `
      attribute vec3 sway;
      attribute vec2 kind;
      uniform float gust;
      varying vec2 at, cast_;
      void main() {
        at = uv;
        cast_ = kind;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position + sway * gust, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform float weight;
      varying vec2 at, cast_;
      void main() {
        float mask;
        if (cast_.x < 0.5) {
          mask = 1.0 - smoothstep(0.25, 1.0, length(at));
        } else if (cast_.x < 1.5) {
          // A fir: wide at the foot, ragged tiers, a soft point.
          float h = at.y * 0.5 + 0.5;
          float half_ = (1.0 - h) * 0.82 + 0.04 + 0.12 * fract(h * 6.0) * (1.0 - h);
          mask = (1.0 - smoothstep(half_ - 0.22, half_ + 0.14, abs(at.x))) * smoothstep(0.0, 0.14, h) * (1.0 - smoothstep(0.86, 1.0, h)) * (1.0 - smoothstep(0.85, 1.0, abs(at.x)));
        } else {
          float h = at.y * 0.5 + 0.5;
          mask = (1.0 - smoothstep(0.1, 1.0, abs(at.x) / (0.45 + 0.55 * h))) * smoothstep(0.0, 0.08, h) * (1.0 - smoothstep(0.35, 1.0, h));
        }
        // Takes away mostly the warm light, which is what the fire gave.
        gl_FragColor = vec4(vec3(1.0) - vec3(0.8, 0.92, 1.0) * mask * cast_.y * weight, 1.0);
      }`,
  });
  const mesh = (casts: Cast[]): Mesh => {
    const out = new Mesh(geometry(casts), material);
    out.renderOrder = 1;
    out.frustumCulled = false;
    return out;
  };
  return {
    room: mesh(room),
    side: mesh(side),
    update(time, fire) {
      uniforms.gust.value =
        Math.sin(time * 7.3) * 0.55 +
        Math.sin(time * 11.9 + 1.7) * 0.3 +
        Math.sin(time * 2.6) * 0.5;
      uniforms.weight.value = Math.min(1.15, fire) * (0.88 + 0.12 * Math.sin(time * 9.1 + 0.6));
    },
  };
}
