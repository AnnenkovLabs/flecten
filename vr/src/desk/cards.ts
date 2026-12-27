import { Group } from "three";
import type { Card, CardChoice, Touch } from "../contracts";
import {
  CORAL,
  createArrival,
  createBoard,
  FRAME,
  INK,
  MONO,
  PAD,
  SANS,
  SOFT,
  TONES,
  type Tone,
  TYPE,
  WELL,
} from "../surface";
import { t } from "../text";
import { contactShadow } from "./materials";
import { lines, rest } from "./place";
import { tap } from "./sound";

const WIDTH = 300;
const CONTENT = WIDTH - 2 * FRAME - 2 * PAD;
const HOLD = 1;
/** Lines of the command or the plan on one page. */
const PAGE = 8;
/** Tipped back towards the eyes of a seated person. */
const LEAN = 0.58;
/** Where the lower edge stands on the table. */
const AT = 0.3;
const TONE: Record<Card["choices"][number]["tone"], Tone> = {
  yes: "moss",
  no: "coral",
  plain: "plum",
};
const TITLE = `800 ${TYPE.heading + 1}px ${SANS}`;
const COMMAND = `500 13px ${MONO}`;
const PROSE = `600 ${TYPE.body}px ${SANS}`;
const RISK = `800 ${TYPE.body}px ${SANS}`;
const CHOICE = `800 ${TYPE.strong}px ${SANS}`;
const NOTE = `600 ${TYPE.small}px ${SANS}`;

export interface Cards {
  object: Group;
  show(card: Card): void;
  close(id: string): void;
  /** Upright and centred for a card floating in front of the person, or back on the table. */
  float(on: boolean): void;
  readonly current: Card | undefined;
  update(dt: number): void;
}

interface Choice {
  id: string;
  tone: Tone;
  rows: string[];
  slow: boolean;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What goes where on one card, decided before the board takes its size. */
function compose(card: Card) {
  const title = lines(card.title, TITLE, CONTENT);
  // First the exact thing to be allowed, then in plain words why it needs care.
  const font = card.kind === "approval" ? COMMAND : PROSE;
  const body = card.detail
    ? lines(card.detail.replaceAll("\t", "  "), font, CONTENT - 16, Number.POSITIVE_INFINITY)
    : [];
  const pages = Math.max(1, Math.ceil(body.length / PAGE));
  const window = Math.min(PAGE, body.length);
  const risks = card.risks?.length ? lines(card.risks.join(". "), RISK, CONTENT) : [];
  let y = PAD + title.length * 24 + 6;
  const well = y;
  if (window) y += window * 17 + 20;
  const pager = y;
  if (pages > 1) y += 38;
  const risk = y;
  if (risks.length) y += risks.length * 17 + 6;
  const stacked = card.choices.length > 2;
  const w = stacked ? CONTENT : (CONTENT - 10) / 2;
  const choices: Choice[] = card.choices.map((choice) => {
    const slow = card.dangerous === true && choice.tone === "yes";
    // A second line says what a permission still waits for.
    const noted = slow || (card.kind === "approval" && choice.tone === "yes" && pages > 1);
    const rows = lines(choice.label, CHOICE, w - 14);
    return {
      id: choice.id,
      tone: TONE[choice.tone],
      rows,
      slow,
      x: PAD,
      y: 0,
      w,
      h: Math.max(stacked ? 32 : 46, rows.length * 17 + (noted ? 28 : 16)),
    };
  });
  const row = Math.max(0, ...choices.map((choice) => choice.h));
  choices.forEach((choice, i) => {
    if (!stacked) {
      choice.x = PAD + i * (w + 10);
      choice.h = row;
    }
    choice.y = stacked ? y : y + 4;
    if (stacked) y += choice.h + 8;
  });
  if (!stacked) y += row + 4;
  const hint = y + 12;
  if (card.kind === "question") y += 16;
  return {
    title,
    body,
    font,
    pages,
    window,
    risks,
    well,
    pager,
    risk,
    choices,
    hint,
    height: y + PAD + 2 * FRAME,
  };
}

/** Questions and permissions, on a framed board that rises in front of the teammate. */
export function createCards(
  touch: Touch,
  answer: (card: string, choice: CardChoice) => void,
): Cards {
  const queue: Card[] = [];
  const object = new Group();
  const stand = new Group();
  let shown: ReturnType<typeof compose> | undefined;
  /** Seconds before a floating card accepts a tap: hands are still swinging when it appears. */
  let unarmed = 0;
  let floating = false;
  let answered = "";
  let page = 0;
  /** The last page has been on the board: only then can a permission be given. */
  let read = false;
  const picked = new Set<string>();

  function choose(card: Card, choice: CardChoice & { id: string }): void {
    if (answered === card.id || unarmed > 0) return;
    answered = card.id;
    tap("wood", 0.8);
    answer(card.id, choice);
  }

  function press(card: Card, id: string): void {
    if (!card.multiple || id === "skip") {
      choose(card, { id });
      return;
    }
    if (unarmed > 0) return;
    if (id === "done") {
      if (picked.size) choose(card, { id, ids: [...picked] });
      return;
    }
    if (!picked.delete(id)) picked.add(id);
    board.redraw();
  }

  function turn(): void {
    if (!shown) return;
    page = (page + 1) % shown.pages;
    read ||= page === shown.pages - 1;
    board.redraw();
  }

  const board = createBoard({
    width: WIDTH,
    height: 200,
    touch,
    tap: () => tap("paper", 0.6),
    paint({ g, w, button }) {
      const card = queue[0];
      if (!card || !shown) return;
      g.fillStyle = INK;
      g.font = TITLE;
      shown.title.forEach((line, i) => {
        g.fillText(line, PAD, PAD + 17 + i * 24);
      });
      if (shown.window) {
        g.fillStyle = WELL;
        g.beginPath();
        g.roundRect(PAD, shown.well, w - 2 * PAD, shown.window * 17 + 12, 5);
        g.fill();
        g.fillStyle = INK;
        g.font = shown.font;
        shown.body.slice(page * PAGE, (page + 1) * PAGE).forEach((line, i) => {
          g.fillText(line, PAD + 8, shown!.well + 18 + i * 17);
        });
      }
      if (shown.pages > 1) {
        button({
          id: "page",
          x: PAD,
          y: shown.pager,
          w: 130,
          h: 30,
          tone: "amber",
          label: t(page === shown.pages - 1 ? "Back to top" : "Show more"),
          press: turn,
        });
        g.fillStyle = SOFT;
        g.font = NOTE;
        g.fillText(`${page + 1} / ${shown.pages}`, PAD + 140, shown.pager + 20);
      }
      g.fillStyle = CORAL;
      g.font = RISK;
      shown.risks.forEach((line, i) => {
        g.fillText(line, PAD, shown!.risk + 13 + i * 17);
      });
      if (card.kind === "question") {
        g.fillStyle = SOFT;
        g.font = NOTE;
        g.fillText(t("You can also answer by voice"), PAD, shown.hint);
      }
      for (const choice of shown.choices) {
        const locked = card.kind === "approval" && choice.tone === "moss" && !read;
        const tone = locked ? "plum" : picked.has(choice.id) ? "moss" : choice.tone;
        const down = button({
          id: choice.id,
          x: choice.x,
          y: choice.y,
          w: choice.w,
          h: choice.h,
          tone,
          ...(locked
            ? {}
            : choice.slow
              ? {
                  hold(_hand, seconds) {
                    board.progress(choice.id, Math.max(0.01, seconds / HOLD));
                    if (seconds >= HOLD) choose(card, { id: choice.id });
                  },
                  release: () => board.progress(choice.id, 0),
                }
              : { press: () => press(card, choice.id) }),
        });
        const note = locked
          ? t("Read to the end first")
          : choice.slow
            ? t("Hold for one second")
            : undefined;
        g.fillStyle = TONES[tone].ink;
        g.textAlign = "center";
        g.font = CHOICE;
        const top =
          choice.y +
          choice.h / 2 -
          (choice.rows.length - 1) * 8.5 -
          (note ? 7 : 0) +
          5 +
          (down ? 0.6 : 0);
        choice.rows.forEach((line, i) => {
          g.fillText(line, choice.x + choice.w / 2, top + i * 17);
        });
        if (note) {
          g.font = NOTE;
          g.fillText(note, choice.x + choice.w / 2, top + choice.rows.length * 17 - 2);
        }
        g.textAlign = "left";
      }
    },
  });
  const shadow = contactShadow(0.29, 0.06, 0.34);
  stand.add(shadow, board.object);
  object.add(stand);
  const arrival = createArrival(object);

  /** On the table with its lower edge down, or upright around its own middle in the air. */
  function place(): void {
    shadow.visible = !floating;
    stand.position.z = floating ? 0 : AT;
    if (!floating) {
      rest(board.object, board.height, LEAN);
      return;
    }
    board.object.rotation.set(0, 0, 0);
    board.object.position.set(0, 0, 0);
  }

  function present(): void {
    const card = queue[0];
    if (!card) {
      arrival.hide();
      return;
    }
    shown = compose(card);
    page = 0;
    read = shown.pages === 1;
    picked.clear();
    board.progress("allow", 0);
    board.setSize(WIDTH, shown.height);
    place();
    arrival.show();
    tap("slide", 0.9);
  }

  return {
    object,
    show(card) {
      // The same card again: its answer did not arrive, so it can be given again.
      if (answered === card.id) answered = "";
      queue.push(card);
      if (queue.length === 1) present();
    },
    float(on) {
      floating = on;
      unarmed = on ? 0.6 : 0;
      place();
    },
    close(id) {
      const index = queue.findIndex((one) => one.id === id);
      if (index < 0) return;
      queue.splice(index, 1);
      if (index === 0) present();
    },
    get current() {
      return queue[0];
    },
    update(dt) {
      unarmed = Math.max(0, unarmed - dt);
      arrival.update(dt);
    },
  };
}
