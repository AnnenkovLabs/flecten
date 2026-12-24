// The things that are cut: cubes, all in one instanced draw, their halves included.
import {
  type CanvasTexture,
  type Color,
  DoubleSide,
  DynamicDrawUsage,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  Quaternion,
  ShaderMaterial,
  Vector3,
} from "three";
import type { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { surface } from "./ground";
import { WOOL } from "./material";
import { FRAGMENT, VERTEX } from "./present-look";
import { boxReach, SIZE } from "./present-shape";
import type { Kit } from "./types";

const FLYING = 24;
const HALVES = 24;
/** Metres a second the two halves leave each other at half, and what is left of the flight towards the person. */
const APART = 2;
const ONWARD = 0.3;
/** They get out of the view: at least this fast away from the middle, and down. */
const ASIDE = 3.7;
const GRAVITY = 9;
/** A cube cut below this height burns where nothing comes, so it may take longer. */
const LOW = 0.95;

interface Half {
  age: number;
  life: number;
  shade: number;
  position: Vector3;
  turn: Quaternion;
  velocity: Vector3;
  axis: Vector3;
  spin: number;
  tone: Color;
  slice: [number, number, number, number];
}

export interface Presents {
  object: InstancedMesh;
  /** A new frame of instances. */
  start(): void;
  add(
    at: Vector3,
    turn: Quaternion,
    scale: number,
    tone: Color,
    arrow: number,
    dot: boolean,
    missed?: boolean,
  ): void;
  /** Opens one along the plane normal.p = offset (object space) and throws the halves past the person. */
  split(
    at: Vector3,
    turn: Quaternion,
    tone: Color,
    arrow: number,
    dot: boolean,
    normal: Vector3,
    offset: number,
    swing: Vector3,
    speed: number,
    middle: number,
  ): void;
  /** Moves the halves on and hands everything to the GPU. */
  end(dt: number): void;
  clear(): void;
}

export function createPresents(
  geometry: RoundedBoxGeometry,
  map: CanvasTexture,
  kit: Kit,
): Presents {
  const count = FLYING + HALVES;
  const attribute = (): InstancedBufferAttribute =>
    new InstancedBufferAttribute(new Float32Array(count * 4), 4).setUsage(DynamicDrawUsage);
  const slice = attribute();
  const mark = attribute();
  geometry.setAttribute("slice", slice);
  geometry.setAttribute("mark", mark);
  const object = new InstancedMesh(
    geometry,
    new ShaderMaterial({
      uniforms: { map: { value: map } },
      side: DoubleSide,
      vertexShader: VERTEX,
      fragmentShader: FRAGMENT,
    }),
    count,
  );
  object.frustumCulled = false;
  object.instanceMatrix.setUsage(DynamicDrawUsage);
  object.setColorAt(0, WOOL.iris);
  object.instanceColor!.setUsage(DynamicDrawUsage);
  object.count = 0;

  const halves: Half[] = Array.from({ length: HALVES }, () => ({
    age: 9,
    life: 1,
    shade: 0,
    position: new Vector3(),
    turn: new Quaternion(),
    velocity: new Vector3(),
    axis: new Vector3(1, 0, 0),
    spin: 0,
    tone: WOOL.iris,
    slice: [0, 0, 0, -1] as [number, number, number, number],
  }));
  const matrix = new Matrix4();
  const size = new Vector3();
  const out = new Vector3();
  const turning = new Quaternion();
  const box = new Vector3().setScalar(SIZE / 2);
  let used = 0;
  let next = 0;

  const write = (
    at: Vector3,
    turn: Quaternion,
    scale: number,
    tone: Color,
    cut: readonly number[] | undefined,
    arrow: number,
    dot: number,
    shade: number,
    burnt: number,
  ): void => {
    if (used >= count) return;
    object.setMatrixAt(used, matrix.compose(at, turn, size.setScalar(scale)));
    object.setColorAt(used, tone);
    slice.setXYZW(used, cut?.[0] ?? 0, cut?.[1] ?? 0, cut?.[2] ?? 0, cut?.[3] ?? -1);
    mark.setXYZW(used, arrow, dot, shade, burnt);
    used++;
  };
  const golden = (tone: Color): number => (tone === WOOL.gold ? 1 : 0);

  return {
    object,
    start: () => (used = 0),
    add(at, turn, scale, tone, arrow, dot, missed) {
      const shade = missed ? -1 : golden(tone);
      write(at, turn, scale, tone, undefined, arrow, dot ? 1 : 0, shade, 0);
    },
    split(at, turn, tone, _arrow, _dot, normal, offset, swing, speed, middle) {
      const away = at.x >= middle ? 1 : -1;
      for (let side = 1; side >= -1; side -= 2) {
        const half = halves[next++ % HALVES]!;
        half.age = 0;
        half.life = (at.y < LOW ? 0.7 : 0.35) + Math.random() * 0.28;
        half.tone = tone;
        half.shade = golden(tone);
        half.slice[0] = normal.x * side;
        half.slice[1] = normal.y * side;
        half.slice[2] = normal.z * side;
        half.slice[3] = offset * side;
        half.turn.copy(turn);
        out.copy(normal).applyQuaternion(turn).multiplyScalar(side);
        half.position.copy(at).addScaledVector(out, 0.02);
        // Apart along the true plane and on with the swing, then out of the way: aside and down.
        half.velocity
          .copy(out)
          .multiplyScalar(APART)
          .addScaledVector(swing, Math.min(2.2, speed * 0.3));
        half.velocity.x = away * Math.max(ASIDE, ASIDE + 1.2 + away * half.velocity.x);
        half.velocity.y = Math.min(half.velocity.y, 0.3) - 1.4;
        half.velocity.z = ONWARD;
        half.axis.crossVectors(out, swing).normalize();
        half.spin = side * (5 + Math.min(6, speed));
      }
    },
    end(dt) {
      const origin = kit.arena.object.position;
      for (const half of halves) {
        if (half.age >= half.life) continue;
        half.age += dt;
        if (half.age >= half.life) continue;
        const { position, velocity, tone, slice: cut } = half;
        velocity.y -= GRAVITY * dt;
        position.addScaledVector(velocity, dt);
        half.turn.premultiply(turning.setFromAxisAngle(half.axis, half.spin * dt));
        const floor = surface(position.x - origin.x, position.z - origin.z).y;
        const reach = boxReach(half.turn, cut, box);
        if (position.y - reach < floor) {
          position.y = floor + reach;
          velocity.multiplyScalar(0.5);
          velocity.y = Math.abs(velocity.y) * 0.4;
        }
        // A half is told apart by how far it has burnt; where the arrow was, its age.
        write(position, half.turn, 1, tone, cut, half.age, 0, half.shade, half.age / half.life);
      }
      object.count = used;
      object.instanceMatrix.needsUpdate = true;
      object.instanceColor!.needsUpdate = true;
      slice.needsUpdate = mark.needsUpdate = true;
    },
    clear() {
      for (const half of halves) half.age = half.life;
      used = object.count = 0;
    },
  };
}
