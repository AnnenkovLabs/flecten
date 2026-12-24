// After a round: the result on a board within reach, the stitched patch landing on it, and two buttons.
import { type CanvasTexture, Group, Vector3 } from "three";
import type { Frame, RoundResult, Touch } from "../contracts";
import { AMBER, createBoard, createButton, INK, SANS, SOFT, settle } from "../surface";
import { t } from "../text";
import { WOOL } from "./material";
import { createHoop } from "./signs";
import type { Kit } from "./types";

export type Choice = "again" | "back";

export interface Ending {
  object: Group;
  /** Stands the board in front of where the person looks now. */
  begin(result: RoundResult, chain: number, head: Frame["head"]): void;
  /** Their choice, or "back" by itself. `hurried`: the work is done, so only a short look. */
  update(frame: Frame, kit: Kit, hurried: boolean): Choice | undefined;
}

const PATCH = 0.068;

/** Keeps the best score of each round in this browser. True when this one beats it. */
function record(kind: RoundResult["kind"], score: number): boolean {
  try {
    const key = `flecten.vr.best.${kind}`;
    const best = Number(localStorage.getItem(key)) || 0;
    if (score > best) localStorage.setItem(key, String(score));
    return best > 0 && score > best;
  } catch {
    return false;
  }
}

const clock = (seconds: number): string =>
  `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;

export function createEnding(map: CanvasTexture, touch: Touch | undefined): Ending {
  let figures: Array<[label: string, value: string]> = [];
  let energy = "";
  const board = createBoard({
    width: 380,
    height: 210,
    paint({ g, w, h }) {
      g.textAlign = "center";
      g.textBaseline = "middle";
      figures.forEach(([label, value], i) => {
        const x = (w * (2 * i + 1)) / 6;
        g.fillStyle = SOFT;
        g.font = `600 12.5px ${SANS}`;
        g.fillText(label, x, 78, w / 3 - 8);
        g.fillStyle = INK;
        g.font = `800 34px ${SANS}`;
        g.fillText(value, x, 108, w / 3 - 8);
      });
      g.fillStyle = AMBER;
      g.font = `800 24px ${SANS}`;
      g.fillText(energy, w / 2, h - 36, w - 40);
    },
  });
  let choice: Choice | undefined;
  let time = 0;
  const press = (next: Choice) => (): void => {
    // A swing that is still going must not choose.
    if (time > 1.2) choice = next;
  };
  const again = createButton({
    label: t("Again"),
    tone: "amber",
    width: 186,
    height: 62,
    touch,
    onPress: press("again"),
  });
  const back = createButton({
    label: t("Back to the table"),
    tone: "plum",
    width: 186,
    height: 62,
    touch,
    onPress: press("back"),
  });
  again.object.position.set(-0.098, -0.146, 0.006);
  back.object.position.set(0.098, -0.146, 0.006);
  const patch = createHoop(map, PATCH, WOOL.coral);
  const object = new Group();
  object.add(board.object, again.object, back.object, patch.object);
  const ahead = new Vector3();
  const home = new Vector3(0, 0.122, 0.022);
  let squats = false;
  let left = 15;
  let landed = false;
  let y = 0;

  return {
    object,
    begin(result, chain, head) {
      time = 0;
      choice = undefined;
      landed = false;
      squats = result.kind === "squats";
      left = squats ? 4 : 15;
      const best = record(result.kind, result.score);
      const word = best
        ? t("Best!")
        : result.accuracy >= 0.85
          ? t("Brilliant")
          : result.accuracy >= 0.6
            ? t("Strong")
            : t("Lovely");
      patch.stitch(String(result.score), word);
      figures = [
        [t("Best chain"), String(chain)],
        [t("Accuracy"), `${Math.round(result.accuracy * 100)}%`],
        [t("Time"), clock(result.seconds)],
      ];
      energy = t("about {kcal} kcal", { kcal: Math.max(1, Math.round(result.calories)) });
      board.redraw();
      again.setLabel(t("Again"));
      back.setLabel(t("Back to the table"));
      ahead.set(0, 0, -1).applyQuaternion(head.quaternion);
      const yaw = Math.atan2(-ahead.x, -ahead.z);
      y = head.position.y - 0.13;
      // At arm's length: the buttons are pressed with a finger or pointed at.
      object.position.set(
        head.position.x - Math.sin(yaw) * 0.56,
        y,
        head.position.z - Math.cos(yaw) * 0.56,
      );
      object.rotation.set(0, yaw, 0);
      object.rotateX(-0.2);
    },
    update(frame, kit, hurried) {
      const before = time;
      time += frame.dt;
      if (hurried) left = Math.min(left, time + 5);
      // The board rises, then the patch drops onto it, turning.
      const rise = settle(Math.min(1, time / 0.35));
      object.position.y = y - 0.07 * (1 - rise);
      object.scale.setScalar(Math.max(0.001, 0.7 + 0.3 * rise));
      const fall = Math.max(0, Math.min(1, (time - 0.25) / 0.7));
      const eased = settle(fall);
      patch.object.visible = fall > 0;
      patch.object.position.set(home.x, home.y + 0.3 * (1 - eased), home.z + 0.05 * (1 - fall));
      patch.object.rotation.z = (1 - eased) * 4;
      if (before < 0.25 && time >= 0.25) kit.effects.play("swell", 0.5);
      if (!landed && fall >= 0.75) {
        landed = true;
        object.updateWorldMatrix(true, true);
        patch.object.getWorldPosition(ahead);
        kit.fibres.burst(ahead, WOOL.gold, 46, 1.1);
        kit.fibres.burst(ahead, WOOL.iris, 36, 0.9);
        kit.fibres.burst(ahead, WOOL.coral, 28, 0.7);
        kit.effects.play("snip", 0.5, 0, 0.7);
        kit.buzz(0, "hit");
        kit.buzz(1, "hit");
      }
      return choice ?? (time >= left || (squats && time >= 4) ? "back" : undefined);
    },
  };
}
