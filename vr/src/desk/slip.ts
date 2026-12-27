import { Group } from "three";
import type { Touch } from "../contracts";
import { AMBER, createArrival, createTag, GRAPHITE, INK, SANS, SOFT, TYPE } from "../surface";
import { t } from "../text";
import { contactShadow } from "./materials";
import { rest } from "./place";
import { tap } from "./sound";

const segmenter = new Intl.Segmenter(undefined, { granularity: "word" });
const SHOWN_SECONDS = 12;
const WIDTH = 280;
const PAD = 16;
/** A word is a button: 30 mm high, 6 mm and more from the next one. */
const ROW = 36;
const APART = 9;
const LEAN = 0.72;
const FONT = `800 ${TYPE.strong + 1}px ${SANS}`;

export interface Slip {
  object: Group;
  show(text: string): void;
  /** The word waiting to be replaced, if the person tapped one. */
  readonly picking: boolean;
  /** Replaces the tapped word: the corrected sentence, and the two words. */
  replace(word: string): { text: string; was: string; now: string } | undefined;
  hide(): void;
  update(dt: number): void;
}

interface Placed {
  part: string;
  index: number;
  word: boolean;
  x: number;
  row: number;
  width: number;
}

/** What the person said, on a felt tag; a wrong word is tapped and said or typed again. */
export function createSlip(touch: Touch, picked: (word: string) => void): Slip {
  let parts: string[] = [];
  let placed: Placed[] = [];
  let chosen = -1;
  let left = 0;
  const object = new Group();
  const lift = new Group();
  const ruler = document.createElement("canvas").getContext("2d")!;

  /** Where every word goes, so the tag can be sized before it is painted. */
  function arrange(): void {
    ruler.font = FONT;
    placed = [];
    let x = PAD;
    let row = 0;
    parts.forEach((part, index) => {
      const width = ruler.measureText(part).width + (part.trim() ? 0 : APART);
      if (x > PAD && x + width > WIDTH - PAD && part.trim()) {
        x = PAD;
        row++;
      }
      if (x === PAD && !part.trim()) return;
      placed.push({
        part,
        index,
        width,
        x,
        row,
        word: [...segmenter.segment(part)].some((one) => one.isWordLike),
      });
      x += width;
    });
  }

  const tag = createTag({
    width: WIDTH,
    height: 90,
    touch,
    tap: () => tap("paper", 0.6),
    paint({ g, h, button }) {
      g.fillStyle = SOFT;
      g.font = `600 ${TYPE.small + 0.5}px ${SANS}`;
      g.fillText(t(chosen < 0 ? "You said" : "Say the right word, or type it"), PAD, 22);
      if (chosen < 0) g.fillText(t("Tap a wrong word to fix it"), PAD, h - 12);
      g.font = FONT;
      for (const one of placed) {
        const y = 43 + one.row * ROW;
        if (one.word)
          button({
            id: String(one.index),
            x: one.x - 3,
            y: y - 20,
            w: one.width + 6,
            h: ROW - 6,
            press: () => pick(one.index),
          });
        if (one.index === chosen) {
          g.fillStyle = AMBER;
          g.beginPath();
          g.roundRect(one.x - 3, y - 15, one.width + 6, 20, 4);
          g.fill();
        }
        g.fillStyle = one.index === chosen ? GRAPHITE : INK;
        g.fillText(one.part, one.x, y);
      }
    },
  });
  lift.add(contactShadow(0.27, 0.05, 0.3), tag.object);
  object.add(lift);
  const arrival = createArrival(lift);

  function redraw(): void {
    arrange();
    const height = 43 + (placed.at(-1)?.row ?? 0) * ROW + (chosen < 0 ? 32 : 16);
    tag.setSize(WIDTH, height);
    rest(tag.object, height, LEAN);
  }

  function pick(index: number): void {
    chosen = index;
    left = SHOWN_SECONDS * 2;
    redraw();
    picked(parts[index]!);
  }

  const hide = () => {
    arrival.hide();
    chosen = -1;
    left = 0;
  };
  return {
    object,
    show(text) {
      parts = [...segmenter.segment(text)].map((one) => one.segment);
      chosen = -1;
      left = SHOWN_SECONDS;
      redraw();
      arrival.show();
    },
    get picking() {
      return chosen >= 0;
    },
    replace(word) {
      if (chosen < 0) return undefined;
      const was = parts[chosen]!;
      const now = word.trim();
      parts[chosen] = now;
      chosen = -1;
      left = SHOWN_SECONDS;
      redraw();
      return { text: parts.join(""), was, now };
    },
    hide,
    update(dt) {
      if (left > 0) {
        left -= dt;
        if (left <= 0) hide();
      }
      arrival.update(dt);
    },
  };
}
