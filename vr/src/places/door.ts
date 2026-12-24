/** A door that opens: the leaf on its hinges, warm light in the gap, a sign, and a place to press. */
import { Box3, Group, type Mesh, type Object3D, Vector3 } from "three";
import type { Touch } from "../contracts";
import { DOOR, type DoorAt, LEAF_FRONT, onDoor } from "../room/door";
import { createSurface, fit, INK, SANS, type Surface, wrap } from "../surface";
import { warmGap } from "./effects";

const SWING = (70 * Math.PI) / 180;
export const OPENING = 0.45;
/** Signs are painted at half size and shown twice as large: they are read from across a room. */
const SCALE = 2;

export interface Sign {
  /** Half the size it is seen at, millimetres. */
  width: number;
  height: number;
  /** Half the letter size, millimetres. */
  size: number;
  /** Where its middle hangs on the door. */
  y: number;
  text(): string;
}

/** A felt board with a name on it, two lines at the most. */
export function createSign(sign: Sign): Surface {
  const surface = createSurface({
    width: sign.width,
    height: sign.height,
    frame: true,
    look: "felt",
    paint({ g, w, h }) {
      g.font = `800 ${sign.size}px ${SANS}`;
      g.fillStyle = INK;
      g.textAlign = "center";
      g.textBaseline = "middle";
      const room = w - 20;
      const lines = sign.height > sign.size * 3 ? 2 : 1;
      const rows = lines > 1 ? wrap(g, sign.text(), room, lines) : [fit(g, sign.text(), room)];
      const step = sign.size * 1.16;
      rows.forEach((row, i) => {
        g.fillText(row, w / 2, h / 2 + 1 + (i - (rows.length - 1) / 2) * step);
      });
    },
  });
  surface.object.scale.setScalar(SCALE);
  return surface;
}

export interface Door {
  /** Everything of the door that the room behind it does not have already. */
  object: Object3D;
  /** A place without a project has no door. */
  show(on: boolean): void;
  open(): void;
  shut(): void;
  update(dt: number): void;
}

export function createDoor(options: {
  at: DoorAt;
  leaf: Mesh;
  touch: Touch;
  sign: Surface | undefined;
  signY?: number;
  creak(): void;
  press(): void;
}): Door {
  const { at, leaf, touch, sign } = options;
  const object = new Group();
  const pivot = new Group();
  const hung = new Group();
  const [hx, , hz] = onDoor(at, -DOOR.width / 2 + 0.008, 0, 0.032);
  pivot.position.set(hx, 0, hz);
  hung.position.set(-hx, 0, -hz);
  hung.add(leaf);
  pivot.add(hung);
  if (sign) {
    sign.object.position.set(...onDoor(at, 0, options.signY ?? 1.42, LEAF_FRONT + 0.02));
    sign.object.rotation.y = at.yaw;
    hung.add(sign.object);
  }
  const gap = warmGap(DOOR.width - 0.01, DOOR.height - 0.02);
  // In front of anything on the wall behind, and hidden inside the leaf until it swings.
  gap.position.set(...onDoor(at, 0, DOOR.height / 2, 0.04));
  gap.rotation.y = at.yaw;
  gap.visible = false;
  const hit = new Group();
  hit.position.set(...onDoor(at, 0, 0, LEAF_FRONT + 0.012));
  hit.rotation.y = at.yaw;
  const spots = [
    new Box3(
      new Vector3(-DOOR.width / 2, 0.05, -0.004),
      new Vector3(DOOR.width / 2, DOOR.height, 0),
    ),
  ];
  touch.add({
    object: hit,
    spots: () => spots,
    press(hand) {
      hand.haptic(0.5, 25);
      options.press();
    },
  });
  object.add(pivot, gap, hit);
  let age: number | undefined;
  const shut = (): void => {
    age = undefined;
    pivot.rotation.y = 0;
    gap.visible = false;
  };
  return {
    object,
    show(on) {
      pivot.visible = hit.visible = on;
    },
    open() {
      age = 0;
      gap.visible = true;
      options.creak();
    },
    shut,
    update(dt) {
      if (age === undefined) return;
      age = Math.min(OPENING, age + dt);
      const k = age / OPENING;
      pivot.rotation.y = -SWING * k * k * (3 - 2 * k);
    },
  };
}
