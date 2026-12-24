/** Three of the room's hidden things: a mouse in a stocking, one golden ball on the tree, a cuckoo by the clock. */
import {
  BoxGeometry,
  type BufferGeometry,
  CircleGeometry,
  ConeGeometry,
  CylinderGeometry,
  Group,
  Mesh,
  MeshBasicMaterial,
  Shape,
  ShapeGeometry,
  SphereGeometry,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import type { Hand, Touchable } from "../contracts";
import { ambience } from "../sound/ambience";
import { CLOCK, FAR_YAW, FIREPLACE, onFarWall, onHearth, TREE } from "./layout";
import { shaded } from "./shaded";

export interface Hidden {
  group: Group;
  touchable: Touchable;
  update(dt: number): void;
}

const painted = new MeshBasicMaterial({ vertexColors: true });
const solid = (parts: BufferGeometry[]): Mesh => new Mesh(mergeGeometries(parts)!, painted);
const ball = (
  r: number,
  x: number,
  y: number,
  z: number,
  color: number,
  glow = false,
): BufferGeometry => shaded(new SphereGeometry(r, 16, 12).translate(x, y, z), color, glow, true);

/** A target for hand and ray that is never drawn. */
function proxy(radius: number): Mesh {
  return new Mesh(new SphereGeometry(radius, 10, 8), new MeshBasicMaterial({ visible: false }));
}

/** Calls `found` and feels alive under the hand. */
function answering(object: Mesh, found: (hand: Hand) => void): Touchable {
  return {
    object,
    press(hand) {
      hand.haptic(0.45, 45);
      found(hand);
    },
    hover(hand) {
      hand?.haptic(0.08, 15);
    },
  };
}

/** 0 before and after, 1 in the middle, eased both ways. */
const out = (t: number, length: number, ease: number): number => {
  const k = Math.max(0, Math.min(1, Math.min(t, length - t) / ease));
  return k * k * (3 - 2 * k);
};

export function createStocking(found: () => void): Hidden {
  const [x, y, z] = onHearth(0.02, FIREPLACE.mantel - 0.105, FIREPLACE.depth + 0.232);
  const group = new Group();
  group.position.set(x, y, z);
  group.rotation.y = FAR_YAW;
  const mouse = solid([
    ball(0.033, 0, 0, 0, 0xb9a9a2),
    ball(0.019, -0.027, 0.03, -0.004, 0xa8968f),
    ball(0.011, -0.027, 0.03, 0.01, 0xe59a9a),
    ball(0.019, 0.027, 0.03, -0.004, 0xa8968f),
    ball(0.011, 0.027, 0.03, 0.01, 0xe59a9a),
    ball(0.0065, -0.012, 0.008, 0.03, 0x17121c),
    ball(0.0065, 0.012, 0.008, 0.03, 0x17121c),
    ball(0.0022, -0.0105, 0.0105, 0.036, 0xffffff, true),
    ball(0.0022, 0.0135, 0.0105, 0.036, 0xffffff, true),
    ball(0.0075, 0, -0.006, 0.034, 0xe2808a),
  ]);
  mouse.visible = false;
  const hit = proxy(0.11);
  hit.position.y = -0.09;
  group.add(mouse, hit);
  let since = 9;
  return {
    group,
    touchable: answering(hit, () => {
      since = since < 2.6 ? Math.min(since, 0.3) : 0;
      ambience.rustle();
      found();
    }),
    update(dt) {
      since += dt;
      const up = out(since, 2.6, 0.3);
      mouse.visible = up > 0;
      // It squirms its way up, looks about, and drops back in.
      mouse.position.set(
        Math.sin(since * 17) * 0.008 * Math.max(0, 1 - since) + Math.sin(since * 3.1) * 0.006,
        -0.02 + up * 0.062,
        0.004,
      );
      mouse.rotation.set(
        0,
        Math.sin(since * 4.2) * 0.45,
        Math.sin(since * 13) * 0.16 * Math.max(0.2, 1 - since * 0.6),
      );
    },
  };
}

export function createBauble(found: () => void): Hidden {
  // On the side of the crown that faces the chair.
  const toward = new Vector3(-TREE.x, 0, 0.3 - TREE.z).normalize().multiplyScalar(0.35);
  const group = new Group();
  group.position.set(TREE.x + toward.x, 1.1, TREE.z + toward.z);
  group.rotation.y = Math.atan2(toward.x, toward.z);
  const star = new Shape();
  for (let i = 0; i < 10; i++) {
    const a = (i / 10) * Math.PI * 2;
    const r = i % 2 === 0 ? 0.033 : 0.015;
    if (i === 0) star.moveTo(Math.sin(a) * r, Math.cos(a) * r);
    else star.lineTo(Math.sin(a) * r, Math.cos(a) * r);
  }
  const gold = solid([
    ball(0.056, 0, -0.085, 0, 0xd99a22),
    ball(0.012, -0.018, -0.058, 0.047, 0xfff3c4, true),
    shaded(new ShapeGeometry(star).translate(0, -0.09, 0.0575), 0xfff0c0, true),
    shaded(new CylinderGeometry(0.015, 0.017, 0.018, 10).translate(0, -0.028, 0), 0xb98a3a),
    shaded(new CylinderGeometry(0.0022, 0.0022, 0.03, 5).translate(0, -0.008, 0), 0xc9a15c),
  ]);
  const glow = new MeshBasicMaterial({ vertexColors: true });
  gold.material = glow;
  const hit = proxy(0.085);
  hit.position.y = -0.085;
  group.add(gold, hit);
  let since = 9;
  return {
    group,
    touchable: answering(hit, () => {
      since = 0;
      ambience.ring();
      found();
    }),
    update(dt) {
      since += dt;
      const fade = Math.exp(-since * 1.1);
      gold.rotation.z = Math.sin(since * 8.5) * 0.5 * fade;
      gold.rotation.x = Math.sin(since * 7.1 + 1) * 0.18 * fade;
      glow.color.setScalar(1 + Math.exp(-since * 2.2) * 0.9);
    },
  };
}

export function createCuckoo(found: () => void): Hidden {
  const [x, z] = onFarWall(CLOCK.u, FIREPLACE.depth + 0.004);
  const group = new Group();
  group.position.set(x, CLOCK.y, z);
  group.rotation.y = FAR_YAW;
  const top = CLOCK.radius + 0.058;
  const hole = solid([
    // A little house over the clock: front, round doorway, roof.
    shaded(new BoxGeometry(0.12, 0.108, 0.014).translate(0, top, 0.003), 0x8a5a38),
    shaded(new CircleGeometry(0.043, 20).translate(0, top, 0.0105), 0x1a0f0c, true),
    shaded(
      new ConeGeometry(0.103, 0.056, 4)
        .rotateY(Math.PI / 4)
        .scale(1, 1, 0.34)
        .translate(0, top + 0.082, 0.012),
      0x6b3f2a,
    ),
  ]);
  const door = new Group();
  door.position.set(-0.044, top, 0.0115);
  door.add(
    solid([
      shaded(new CircleGeometry(0.044, 20).translate(0.044, 0, 0.001), 0xa06c44),
      ball(0.006, 0.072, 0, 0.004, 0xd9ad5f),
    ]),
  );
  const bird = solid([
    // It comes out standing on its perch.
    shaded(
      new CylinderGeometry(0.005, 0.005, 0.09, 6).rotateX(Math.PI / 2).translate(0, -0.034, -0.03),
      0xc9a15c,
    ),
    ball(0.03, 0, 0, 0, 0x4f86c6),
    ball(0.022, 0, 0.026, 0.016, 0x6ea3dd),
    shaded(
      new ConeGeometry(0.0095, 0.026, 8).rotateX(Math.PI / 2).translate(0, 0.022, 0.048),
      0xe8a45c,
    ),
    ball(0.0045, -0.011, 0.033, 0.034, 0x17121c),
    ball(0.0045, 0.011, 0.033, 0.034, 0x17121c),
    ball(0.017, 0, -0.006, 0.02, 0xf0e6d2),
    shaded(
      new SphereGeometry(0.018, 10, 8).scale(0.45, 0.75, 1.2).translate(-0.028, 0.002, -0.004),
      0x3b6aa8,
      false,
      true,
    ),
    shaded(
      new SphereGeometry(0.018, 10, 8).scale(0.45, 0.75, 1.2).translate(0.028, 0.002, -0.004),
      0x3b6aa8,
      false,
      true,
    ),
  ]);
  bird.visible = false;
  const hit = proxy(CLOCK.radius + 0.03);
  group.add(hole, door, bird, hit);
  let since = 9;
  return {
    group,
    touchable: answering(hit, () => {
      since = since < 3 ? Math.min(since, 0.35) : 0;
      ambience.cuckoo();
      found();
    }),
    update(dt) {
      since += dt;
      const open = out(since, 3, 0.3);
      door.rotation.y = -open * 2.1;
      bird.visible = open > 0.3;
      // Out on its spring, bowing on each call.
      bird.position.set(0, top - 0.008, -0.01 + out(since - 0.15, 2.7, 0.25) * 0.072);
      bird.rotation.x = Math.max(0, Math.sin((since - 0.45) * 5.2)) * 0.34 * open;
    },
  };
}
