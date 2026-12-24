import { Group } from "three";
import type { Touch } from "../contracts";
import {
  AMBER,
  createArrival,
  createBoard,
  createScroller,
  fit,
  INK,
  PAD,
  SOFT,
  scrolled,
  TONES,
  WELL,
} from "../surface";
import { t } from "../text";
import {
  CHOICE,
  CODE,
  CONTENT,
  chevron,
  chosen,
  compose,
  disc,
  GAP,
  LABEL,
  LINE,
  NOTE,
  PRESS,
  PROSE,
  TITLE,
  VALUE,
  type View,
  WIDTH,
  WINDOW,
} from "./list-parts";
import { lines, rest } from "./place";
import { tap } from "./sound";

export type { Choice, Pager, Row, View } from "./list-parts";

const LEAN = 0.48;
/** Near enough to touch it is large enough to read; its smallest button stays 30 mm. */
const SCALE = 0.84;
/** The settling of a board takes at most a quarter of a second here. */
const PACE = 1.4;

export interface List {
  object: Group;
  readonly shown: boolean;
  show(view: View): void;
  hide(): void;
  update(dt: number): void;
}

/** One felt board over the middle of the table: a title, rows, buttons or a text, and a footer. */
export function createList(touch: Touch): List {
  const object = new Group();
  const arrival = createArrival(object);
  const scroller = createScroller();
  let view: View | undefined;
  let plan: ReturnType<typeof compose>;
  let tallest = 0;
  let turned = "";
  let open = false;

  const board = createBoard({
    width: WIDTH,
    height: 200,
    touch,
    tap: () => tap("paper", 0.6),
    paint({ g, w, h, button }) {
      if (!view) return;
      g.textBaseline = "middle";
      if (view.back) {
        const down = button({ id: "back", x: PAD, y: PAD, w: PRESS, h: PRESS, press: view.back });
        disc(g, PAD + PRESS / 2, PAD + PRESS / 2, down);
      }
      g.fillStyle = INK;
      g.font = TITLE;
      const x = PAD + (view.back ? PRESS + 10 : 0);
      const middle = PAD + PRESS / 2 - (plan.title.length > 1 ? 7 : 0);
      plan.title.forEach((line, i) => {
        g.fillText(line, x, middle + i * 25);
      });
      g.fillStyle = SOFT;
      g.font = CODE;
      plan.path.forEach((line, i) => {
        g.fillText(line, PAD, plan.pathAt + 9 + i * 19);
      });
      g.font = NOTE;
      plan.text.forEach((line, i) => {
        g.fillText(line, PAD, plan.textAt + 9 + i * 19);
      });

      plan.rows.forEach((row, i) => {
        const down = button({
          id: `row${i}`,
          x: PAD,
          y: row.y,
          w: CONTENT,
          h: row.h,
          tone: "plum",
          press: row.press,
        });
        const sink = down ? 0.6 : 0;
        if (row.current) chosen(g, row.y, row.h, sink);
        const top = row.y + (row.h - row.label.length * 19 - row.note.length * 18) / 2 + sink;
        g.fillStyle = INK;
        g.font = LABEL;
        row.label.forEach((line, n) => {
          g.fillText(line, PAD + 16, top + 10 + n * 19);
        });
        g.fillStyle = VALUE;
        g.font = NOTE;
        row.note.forEach((line, n) => {
          g.fillText(line, PAD + 16, top + row.label.length * 19 + 9 + n * 18);
        });
        if (!row.value) return;
        const end = PAD + CONTENT - 12 - (row.current ? 28 : 0);
        const value = fit(g, row.value, 150);
        g.textAlign = "right";
        g.fillText(value, end, row.y + row.h / 2 + sink);
        g.textAlign = "left";
        if (!row.running) return;
        g.fillStyle = AMBER;
        g.beginPath();
        g.arc(end - g.measureText(value).width - 9, row.y + row.h / 2 + sink, 4, 0, Math.PI * 2);
        g.fill();
      });

      const page = plan.page;
      if (page) {
        const longest = page.rows.length * LINE - WINDOW;
        scroller.limit(longest);
        g.fillStyle = WELL;
        g.beginPath();
        g.roundRect(PAD, page.at - 4, CONTENT, WINDOW + 8, 6);
        g.fill();
        scrolled(g, PAD, page.at, CONTENT, WINDOW, scroller.offset, () => {
          g.fillStyle = INK;
          page.rows.forEach((row, i) => {
            g.font = row.code ? CODE : PROSE;
            g.fillText(row.text, PAD + 8, page.at + LINE / 2 + i * LINE);
          });
        });
        button({
          id: "page",
          x: PAD,
          y: page.at,
          w: CONTENT,
          h: WINDOW,
          press: (hand) => scroller.grab(hand),
          release: () => scroller.release(),
        });
        if (longest > 0) {
          const end = scroller.offset >= longest;
          button({
            id: "more",
            x: PAD + CONTENT - 160,
            y: page.at + WINDOW + GAP,
            w: 160,
            h: PRESS,
            tone: "plum",
            label: t(end ? "Back to top" : "Show more"),
            press() {
              scroller.offset = end ? 0 : Math.min(longest, scroller.offset + WINDOW - 2 * LINE);
              board.redraw();
            },
          });
        }
      }

      const choices = view.choices ?? [];
      const each = (CONTENT - 10 * (choices.length - 1)) / choices.length;
      choices.forEach((choice, i) => {
        const left = PAD + i * (each + 10);
        const down = button({
          id: `choice${i}`,
          x: left,
          y: plan.choicesAt,
          w: each,
          h: CHOICE,
          tone: choice.tone,
          press: choice.press,
        });
        g.fillStyle = TONES[choice.tone].ink;
        g.font = LABEL;
        g.textAlign = "center";
        const text = lines(choice.label, LABEL, each - 14, 2);
        text.forEach((line, n) => {
          const y = plan.choicesAt + CHOICE / 2 + (n - (text.length - 1) / 2) * 17;
          g.fillText(line, left + each / 2, y + (down ? 0.6 : 0));
        });
        g.textAlign = "left";
      });

      const foot = h - PAD - PRESS;
      button({
        id: "close",
        x: PAD,
        y: foot,
        w: 116,
        h: PRESS,
        tone: "plum",
        label: t("Close"),
        press: view.close,
      });
      const pager = view.pager;
      if (!pager) return;
      const next = w - PAD - 48;
      const previous = next - 72 - 48;
      for (const [id, left, to, press] of [
        ["previous", previous, -1, pager.previous],
        ["next", next, 1, pager.next],
      ] as const) {
        if (press) button({ id, x: left, y: foot, w: 48, h: PRESS, tone: "plum", press });
        g.globalAlpha = press ? 1 : 0.3;
        chevron(g, left + 24, foot + PRESS / 2, to);
        g.globalAlpha = 1;
      }
      g.fillStyle = INK;
      g.font = LABEL;
      g.textAlign = "center";
      g.fillText(pager.label, previous + 84, foot + PRESS / 2);
      g.textAlign = "left";
    },
  });
  board.object.scale.setScalar(SCALE);
  object.add(board.object);

  return {
    object,
    get shown() {
      return open;
    },
    show(next) {
      const fresh = view?.id !== next.id;
      const at = next.reading ? (next.pager?.label ?? "") : "";
      if (fresh || at !== turned) scroller.offset = 0;
      turned = at;
      if (fresh || !open) tallest = 0;
      view = next;
      plan = compose(next);
      tallest = Math.max(tallest, plan.height);
      board.setSize(WIDTH, tallest);
      rest(board.object, tallest * SCALE, LEAN);
      open = true;
      arrival.show();
    },
    hide() {
      open = false;
      scroller.release();
      arrival.hide();
    },
    update(dt) {
      arrival.update(dt * PACE);
      if (scroller.update()) board.redraw();
    },
  };
}
