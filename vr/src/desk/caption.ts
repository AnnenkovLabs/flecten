import { Group, type Mesh } from "three";
import { createArrival, createTag, INK, SANS, TYPE } from "../surface";
import { contactShadow } from "./materials";
import { lines, rest } from "./place";

const WIDTH = 260;
const FONT = `600 ${TYPE.strong + 1}px ${SANS}`;
const LEAN = 0.38;

/** A felt tag with what the teammate says, when it cannot be heard. */
export function createCaption(): {
  object: Group;
  shadow: Mesh;
  show(text: string, seconds?: number): void;
  hide(): void;
  update(dt: number): void;
} {
  const object = new Group();
  const lift = new Group();
  let rows: string[] = [];
  let left = 0;
  const tag = createTag({
    width: WIDTH,
    height: 60,
    paint({ g, w, h }) {
      g.fillStyle = INK;
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.font = FONT;
      rows.forEach((row, i) => {
        g.fillText(row, w / 2, h / 2 + (i - (rows.length - 1) / 2) * 20);
      });
    },
  });
  lift.add(tag.object);
  const shadow = contactShadow(0.22, 0.04, 0.3);
  lift.add(shadow);
  object.add(lift);
  const arrival = createArrival(lift);
  return {
    object,
    shadow,
    show(text, seconds = Math.max(4, text.length * 0.07)) {
      rows = lines(text, FONT, WIDTH - 40);
      left = seconds;
      const height = rows.length * 20 + 36;
      tag.setSize(WIDTH, height);
      rest(tag.object, height, LEAN);
      arrival.show();
    },
    hide() {
      left = 0;
      arrival.hide();
    },
    update(dt) {
      if (left > 0) {
        left -= dt;
        if (left <= 0) arrival.hide();
      }
      arrival.update(dt);
    },
  };
}
