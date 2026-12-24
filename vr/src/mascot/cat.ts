/**
 * A plush cat asleep by the fire, sewn like the teammate: it breathes, an ear twitches,
 * now and then it stretches and yawns, and it purrs when stroked.
 */
import {
  BufferAttribute,
  type BufferGeometry,
  Group,
  InstancedBufferGeometry,
  Mesh,
  MeshBasicMaterial,
  SphereGeometry,
  Vector2,
  Vector3,
  Vector4,
} from "three";
import type { Hand, Touchable } from "../contracts";
import { seeded } from "../room/geometry";
import { CAT } from "../room/layout";
import { ambience } from "../sound/ambience";
import type { Character } from "./characters";
import { type FaceUniforms, type PlushLight, plushMaterial } from "./material";
import { surfaceNets } from "./mesher";
import { createSkeleton } from "./rig";

/** Metres per body unit. */
const SCALE = 0.235;
const SEAT = CAT.seat - 0.012;
const FLOOR = -0.46;

const FUR: Character = {
  outline: 0,
  base: 0xc4a78c,
  shade: 0x664658,
  light: 0xf0dcc2,
  body: [0.5, 0.3, 0],
  face: [0.02, 0.19],
  arm: { shoulder: [0.6, 0], hand: [1, 0], radius: 0.1 },
  feet: false,
};

const clamp = (v: number): number => Math.min(1, Math.max(0, v));
const smooth = (a: number, b: number, v: number): number => {
  const t = clamp((v - a) / (b - a));
  return t * t * (3 - 2 * t);
};
const blend = (a: number, b: number, k: number): number => {
  const h = Math.max(k - Math.abs(a - b), 0) / k;
  return Math.min(a, b) - h * h * k * 0.25;
};

function ellipsoid(x: number, y: number, z: number, rx: number, ry: number, rz: number): number {
  const k0 = Math.hypot(x / rx, y / ry, z / rz);
  const k1 = Math.hypot(x / (rx * rx), y / (ry * ry), z / (rz * rz));
  return k1 > 0 ? (k0 * (k0 - 1)) / k1 : -Math.min(rx, ry, rz);
}

/** Distance to a tapered limb from `a` to `b`. */
function limb(
  p: readonly [number, number, number],
  a: readonly [number, number, number],
  b: readonly [number, number, number],
  ra: number,
  rb: number,
): number {
  const bx = b[0] - a[0];
  const by = b[1] - a[1];
  const bz = b[2] - a[2];
  const t = clamp(
    ((p[0] - a[0]) * bx + (p[1] - a[1]) * by + (p[2] - a[2]) * bz) / (bx * bx + by * by + bz * bz),
  );
  return (
    Math.hypot(p[0] - a[0] - bx * t, p[1] - a[1] - by * t, p[2] - a[2] - bz * t) -
    (ra + (rb - ra) * t)
  );
}

const TAIL = [
  [1.2, -0.3, -0.05],
  [1.05, -0.34, 0.45],
  [0.6, -0.36, 0.66],
  [0.2, -0.37, 0.76],
] as const;

/** Curled on its side: the head faces out at x = 0, the body and tail wrap round to its right. */
function shape(x: number, y: number, z: number): number {
  const p = [x, y, z] as const;
  let body = ellipsoid(x - 0.56, y + 0.1, z + 0.14, 0.7, 0.46, 0.6);
  body = blend(body, Math.hypot(x - 0.96, y + 0.14, z - 0.02) - 0.34, 0.14);
  let head = ellipsoid(x, y - 0.01, z - 0.3, 0.45, 0.39, 0.39);
  for (const side of [-1, 1]) {
    head = blend(
      head,
      limb(p, [side * 0.23, 0.26, 0.3], [side * 0.36, 0.63, 0.27], 0.15, 0.025),
      0.05,
    );
    head = blend(head, Math.hypot(x - side * 0.075, y + 0.14, z - 0.62) - 0.1, 0.08);
  }
  let d = blend(body, head, 0.1);
  for (const side of [-1, 1])
    d = blend(d, ellipsoid(x - side * 0.19, y + 0.36, z - 0.6, 0.15, 0.11, 0.19), 0.05);
  for (let i = 0; i < TAIL.length - 1; i++)
    d = blend(d, limb(p, TAIL[i]!, TAIL[i + 1]!, 0.15 - i * 0.012, 0.138 - i * 0.012), 0.06);
  return Math.max(d, FLOOR - y);
}

/** (breathing, ear: sign is the side, head, paw), from where each vertex sits. */
function weigh(geometry: BufferGeometry): void {
  const position = geometry.getAttribute("position");
  const out = new Float32Array(position.count * 4);
  for (let i = 0; i < position.count; i++) {
    const [x, y, z] = [position.getX(i), position.getY(i), position.getZ(i)];
    const head = 1 - smooth(0.34, 0.62, Math.hypot(x, y - 0.1, z - 0.32));
    const breath = smooth(0.2, 0.7, x) * smooth(-0.4, 0.15, y) * (1 - head);
    const ear = smooth(0.34, 0.6, y) * head * Math.sign(x);
    const paw =
      (1 - smooth(0.12, 0.3, Math.hypot(Math.abs(x) - 0.19, y + 0.36))) * smooth(0.4, 0.62, z);
    out.set([breath, ear, head, paw], i * 4);
  }
  geometry.setAttribute("pose", new BufferAttribute(out, 4));
  geometry.setAttribute("arm", new BufferAttribute(new Float32Array(position.count * 3), 3));
}

export interface Cat {
  group: Group;
  touchable: Touchable;
  update(time: number, dt: number): void;
}

export function createCat(light: PlushLight): Cat {
  const geometry = surfaceNets(shape, 0.084);
  weigh(geometry);
  geometry.computeBoundingSphere();
  geometry.boundingSphere!.radius *= 1.2;
  const fur = new InstancedBufferGeometry();
  fur.setIndex(geometry.getIndex());
  for (const [name, attribute] of Object.entries(geometry.attributes))
    fur.setAttribute(name, attribute);
  fur.instanceCount = 2;
  fur.boundingSphere = geometry.boundingSphere;

  const skeleton = createSkeleton(FUR, FLOOR, 1.1);
  const face: FaceUniforms = {
    face: { value: new Vector3(0.03, 0.19, -0.18) },
    look: { value: new Vector2() },
    lids: { value: new Vector2(1, 0) },
    brows: { value: new Vector2() },
    mouth: { value: new Vector4(0, 0.6, 0, 0) },
    blush: { value: 0 },
  };
  const pose = new Vector4();
  const material = (hair: number, shells: number) => {
    const made = plushMaterial(FUR, skeleton, face, light, hair, shells);
    made.defines = { ...made.defines, CAT: "" };
    made.uniforms.cat = { value: pose };
    made.uniforms.dim = { value: 0.6 };
    return made;
  };
  const group = new Group();
  const body = new Group();
  body.add(new Mesh(geometry, material(0, 0)), new Mesh(fur, material(0.0075 / SCALE, 2)));
  body.scale.setScalar(SCALE);
  body.position.set(-0.11, SEAT - FLOOR * SCALE, -0.02);
  group.position.set(CAT.x, 0, CAT.z);
  group.rotation.y = CAT.yaw;
  const hit = new Mesh(
    new SphereGeometry(0.2, 10, 8).scale(1.2, 0.75, 1),
    new MeshBasicMaterial({ visible: false }),
  );
  hit.position.set(0, SEAT + 0.1, 0);
  group.add(body, hit);

  const random = seeded(71);
  let now = 0;
  let twitchAt = 3;
  let twitchSide = 1;
  let stretchAt = 14;
  /** Seconds of stroking left to answer. */
  let petted = 0;
  let nextPurr = 0;
  const flick = (side: number): void => {
    twitchAt = now;
    twitchSide = side;
  };
  const touchable: Touchable = {
    object: hit,
    press(hand: Hand) {
      flick(random() > 0.5 ? 1 : -1);
      petted = 1.4;
      nextPurr = 0;
      hand.haptic(0.35, 40);
    },
    hold(hand: Hand) {
      petted = 1.4;
      if (now >= nextPurr) {
        ambience.purr();
        hand.haptic(0.18, 260);
        nextPurr = now + 0.85;
      }
    },
  };

  return {
    group,
    touchable,
    update(time, dt) {
      now = time;
      if (petted > 0 && time >= nextPurr) {
        ambience.purr();
        nextPurr = time + 0.85;
      }
      petted = Math.max(0, petted - dt);
      const content = Math.min(1, petted);
      // Ear: a quick double flick.
      const since = time - twitchAt;
      const ear = since >= 0 && since < 0.34 ? Math.abs(Math.sin((since / 0.17) * Math.PI)) : 0;
      if (since > 0.4 && twitchAt <= time) {
        twitchAt = time + 3 + random() * 8;
        twitchSide = random() > 0.5 ? 1 : -1;
      }
      // Stretch: head up, paws out, a yawn, and back to sleep.
      const run = time - stretchAt;
      if (run >= 0 && run - dt < 0) ambience.paw();
      const stretch = run >= 0 && run < 3.6 ? smooth(0, 1, run) * (1 - smooth(2.5, 3.6, run)) : 0;
      if (run >= 3.6) stretchAt = time + 35 + random() * 40;
      pose.set(
        (0.5 - 0.5 * Math.cos(time * (1.75 - content * 0.5))) * (0.05 + content * 0.025),
        twitchSide > 0 ? ear : 0,
        twitchSide < 0 ? ear : 0,
        stretch,
      );
      face.mouth.value.set(stretch * 0.85, 0.6 + content * 0.4, stretch > 0.4 ? stretch : 0, 0);
      face.lids.value.set(1, content * 0.3);
    },
  };
}
