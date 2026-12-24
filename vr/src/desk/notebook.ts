import { Group } from "three";
import type { FileChange } from "../client/changes";
import { baseName } from "../client/labels";
import type { Touch } from "../contracts";
import {
  createBoard,
  createScroller,
  FRAME,
  fit,
  INK,
  PAD,
  SANS,
  SOFT,
  STITCH,
  scrolled,
  TYPE,
} from "../surface";
import { t } from "../text";
import { diffRows, drawRows, LINE, rowsHeight } from "./diff-page";
import { contactShadow, plank } from "./materials";
import { lines, rest } from "./place";
import { tap } from "./sound";

const WIDTH = 290;
const CONTENT = WIDTH - 2 * FRAME - 2 * PAD;
const FILES = 4;
/** A changed file: its name and, under it, how much changed. */
const ROW = 44;
const STEP = ROW + 7;
const LEAN = 0.45;
const STATE = `800 ${TYPE.heading}px ${SANS}`;
/** The coloured strips stay one text height clear of the stitch. */
const STRIP = STITCH + TYPE.code;
/** Height of the window onto the code: whole lines only, so none is cut in half. */
const WINDOW = LINE * 11;

export interface Notebook {
  object: Group;
  setLine(line: string): void;
  refresh(): void;
  update(): void;
}

/** At the side: what the teammate is doing now in one sentence, then the changed files and their lines. */
export function createNotebook(touch: Touch, changes: () => ReadonlyArray<FileChange>): Notebook {
  let line = "";
  let state: string[] = [];
  let open: string | undefined;
  let change: FileChange | undefined;
  let from = 0;
  const scroller = createScroller();
  const object = new Group();

  const board = createBoard({
    width: WIDTH,
    height: 100,
    touch,
    tap: () => tap("paper", 0.6),
    paint({ g, w, h, button }) {
      g.fillStyle = INK;
      g.font = STATE;
      state.forEach((text, i) => {
        g.fillText(text, PAD, PAD + 16 + i * 24);
      });
      let y = PAD + state.length * 24 + 4;
      const list = changes();

      if (change) {
        g.fillStyle = SOFT;
        g.font = `800 ${TYPE.body}px ${SANS}`;
        g.fillText(fit(g, baseName(change.path), CONTENT), PAD, y + 12);
        const top = y + 20;
        const width = w - 2 * STRIP - 8;
        const rows = diffRows(g, change, width);
        scroller.limit(rowsHeight(rows) - WINDOW);
        scrolled(g, STRIP, top, w - 2 * STRIP, WINDOW, scroller.offset, () =>
          drawRows(g, rows, STRIP + 4, top, width),
        );
        button({
          id: "page",
          x: 0,
          y: top,
          w,
          h: WINDOW,
          press: (hand) => scroller.grab(hand),
          release: () => scroller.release(),
        });
        button({
          id: "back",
          x: PAD,
          y: h - PAD - 30,
          w: 80,
          h: 30,
          tone: "plum",
          label: t("Back"),
          press: () => show(undefined),
        });
        const more = rowsHeight(rows) - WINDOW;
        if (more <= 0) return;
        const end = scroller.offset >= more;
        button({
          id: "more",
          x: w - PAD - 130,
          y: h - PAD - 30,
          w: 130,
          h: 30,
          tone: "amber",
          label: t(end ? "Back to top" : "Show more"),
          press() {
            scroller.offset = end ? 0 : Math.min(more, scroller.offset + WINDOW - 2 * LINE);
            board.redraw();
          },
        });
        return;
      }

      if (!list.length) return;
      g.fillStyle = SOFT;
      g.font = `600 ${TYPE.small + 0.5}px ${SANS}`;
      g.fillText(t("Changed files"), PAD, y + 12);
      y += 20;
      for (const file of list.slice(from, from + FILES)) {
        button({
          id: file.path,
          x: PAD,
          y,
          w: CONTENT,
          h: ROW,
          tone: "plum",
          label: baseName(file.path),
          note: t("{add} added, {del} removed", { add: file.add, del: file.del }),
          press: () => show(file.path),
        });
        y += STEP;
      }
      if (list.length <= FILES) return;
      button({
        id: "next",
        x: w - PAD - 130,
        y,
        w: 130,
        h: 30,
        tone: "amber",
        label: t("Show more"),
        press() {
          from = from + FILES < list.length ? from + FILES : 0;
          fill();
        },
      });
    },
  });
  // The board stands on its own small walnut foot.
  const foot = plank(0.19, 0.012, 0.055);
  foot.position.set(0, 0.006, -0.006);
  object.add(contactShadow(0.21, 0.07, 0.4), foot, board.object);

  /** Takes the size of what it has to say: with nothing changed it is just the one sentence. */
  function fill(): void {
    const list = changes();
    change = list.find((one) => one.path === open);
    open = change?.path;
    if (from >= list.length) from = 0;
    state = lines(line, STATE, CONTENT, change ? 3 : 6);
    let height = PAD + state.length * 24 + PAD;
    if (change) height += 20 + WINDOW + 40;
    else if (list.length)
      height += 24 + Math.min(FILES, list.length - from) * STEP + (list.length > FILES ? 36 : 0);
    height += 2 * FRAME;
    if (height !== board.height) board.setSize(WIDTH, height);
    else board.redraw();
    rest(board.object, height, LEAN, 0.01);
  }

  function show(path: string | undefined): void {
    open = path;
    scroller.offset = 0;
    fill();
  }

  fill();
  return {
    object,
    setLine(next) {
      if (next === line) return;
      line = next;
      fill();
    },
    refresh: fill,
    update() {
      if (scroller.update()) board.redraw();
    },
  };
}
