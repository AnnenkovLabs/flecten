import { CylinderGeometry, Group, LatheGeometry, Mesh, SphereGeometry, Vector2 } from "three";
import type { Touch } from "../contracts";
import { createButton } from "../surface";
import { t } from "../text";
import { contactShadow, matte, walnut } from "./materials";
import { rest } from "./place";
import { tap } from "./sound";

const BRASS = 0xd9a44e;

/** A small brass bell on a walnut foot, with its word on a wool tag in front. Ringing it stops the work. */
export function createBell(
  touch: Touch,
  rung: () => void,
): { object: Group; update(dt: number): void } {
  const object = new Group();
  const bell = new Group();
  const profile = [
    [0.042, 0],
    [0.04, 0.004],
    [0.035, 0.01],
    [0.031, 0.026],
    [0.024, 0.04],
    [0.012, 0.047],
    [0.002, 0.049],
  ].map(([x, y]) => new Vector2(x, y));
  const dome = new Mesh(new LatheGeometry(profile, 40), matte(BRASS, 0.9));
  const knob = new Mesh(new SphereGeometry(0.009, 20, 14), matte(BRASS, 0.9));
  knob.position.y = 0.055;
  bell.add(dome, knob);
  bell.position.y = 0.014;
  const foot = walnut(new CylinderGeometry(0.05, 0.054, 0.014, 40));
  foot.position.y = 0.007;

  let shake = 0;
  const ring = (strength: number): void => {
    shake = 1;
    tap("bell", strength);
    rung();
  };
  const label = createButton({
    label: t("Stop"),
    tone: "coral",
    width: 74,
    height: 30,
    touch,
    onPress: () => ring(0.6),
  });
  const front = new Group();
  front.position.z = 0.078;
  rest(label.object, 30, 1.15);
  front.add(label.object);
  object.add(contactShadow(0.1, 0.1), foot, bell, front);

  touch.add({
    object: bell,
    press(hand) {
      hand.haptic(0.9, 80);
      ring(0.6);
    },
  });
  return {
    object,
    update(dt) {
      if (shake <= 0) return;
      shake = Math.max(0, shake - dt * 1.6);
      bell.rotation.z = Math.sin(shake * 40) * 0.12 * shake;
      bell.position.y = 0.014 - Math.max(0, shake - 0.9) * 0.05;
    },
  };
}
