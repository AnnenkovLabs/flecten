/** Away from the chair a wool button follows low in front of the person: back to the table. */
import { type Object3D, Vector3 } from "three";
import type { Frame, Touch } from "../contracts";
import type { Headset } from "../session/headset";
import { createButton, settle } from "../surface";
import { t } from "../text";
import { solid } from "./obstacles";

const AHEAD = 0.5;
const NEAREST = 0.22;
const BELOW = 0.45;
/** The button stays put while the head turns less than this, so it can be looked at and aimed at. */
const LAZY = 0.45;

const wrap = (a: number): number => Math.atan2(Math.sin(a), Math.cos(a));

export function createHomeButton(
  touch: Touch,
  press: () => void,
): {
  object: Object3D;
  update(frame: Frame, head: Headset["head"], wanted: boolean): void;
} {
  const button = createButton({
    label: t("Back to the table"),
    tone: "amber",
    width: 170,
    height: 44,
    touch,
    onPress: press,
  });
  const { object } = button;
  object.visible = false;
  object.rotation.order = "YXZ";
  const goal = new Vector3();
  let yaw = 0;
  let age = 0;
  return {
    object,
    update(frame, head, wanted) {
      if (!wanted) {
        object.visible = false;
        return;
      }
      const fresh = !object.visible;
      if (fresh) {
        yaw = head.yaw;
        age = 0;
        // The language may have changed since it was last shown.
        button.setLabel(t("Back to the table"));
      }
      const off = wrap(head.yaw - yaw);
      yaw += (off - Math.max(-LAZY, Math.min(LAZY, off))) * Math.min(1, frame.dt * 4);
      // Facing a wall or the mantel from close, it comes nearer rather than go inside.
      let ahead = AHEAD + 0.05;
      do {
        ahead -= 0.05;
        goal.set(
          head.x - Math.sin(yaw) * ahead,
          frame.head.position.y - BELOW,
          head.z - Math.cos(yaw) * ahead,
        );
      } while (ahead > NEAREST && solid(goal.x, goal.y, goal.z));
      if (fresh) object.position.copy(goal);
      else object.position.lerp(goal, Math.min(1, frame.dt * 8));
      object.rotation.set(-Math.atan2(BELOW, ahead), yaw, 0);
      age += frame.dt;
      object.scale.setScalar(0.7 + 0.3 * settle(Math.min(1, age / 0.3)));
      object.visible = true;
    },
  };
}
