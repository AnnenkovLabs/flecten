import { AMBER, FRAME, INK, MONO, PAD, SANS, TONES, type Tone } from "../surface";
import { t } from "../text";
import { lines } from "./place";
import type { Block } from "./plain";

/** What the menu board shows, how big it is and its small drawings. */
export const WIDTH = 400;
export const CONTENT = WIDTH - 2 * FRAME - 2 * PAD;
/** A press area: at least 36 mm high, 8 mm apart. */
export const PRESS = 36;
/** A button that may carry two lines. */
export const CHOICE = 48;
export const GAP = 8;
export const LINE = 20;
/** Height of the reading window: whole lines only, so none is cut in half. */
export const WINDOW = LINE * 10;
/** Secondary words on plum wool: the soft colour of the felt is too weak there. */
export const VALUE = "#e9dccd";
export const TITLE = `800 21px ${SANS}`;
export const LABEL = `800 15px ${SANS}`;
export const NOTE = `600 14px ${SANS}`;
export const PROSE = `600 15px ${SANS}`;
export const CODE = `500 14px ${MONO}`;

export interface Row {
  label: string;
  /** Soft, at the right end. */
  value?: string;
  /** Soft, under the label. */
  note?: string;
  current?: boolean;
  running?: boolean;
  press(): void;
}

export interface Choice {
  label: string;
  tone: Tone;
  press(): void;
}

export interface Pager {
  label: string;
  previous?: (() => void) | undefined;
  next?: (() => void) | undefined;
}

export interface View {
  /** The same for every redraw of one page, so the board keeps its height. */
  id: object;
  title: string;
  text?: string | undefined;
  path?: string | undefined;
  rows?: readonly Row[] | undefined;
  choices?: readonly Choice[] | undefined;
  reading?: readonly Block[] | undefined;
  pager?: Pager | undefined;
  back?: (() => void) | undefined;
  close(): void;
}

type Context = CanvasRenderingContext2D;

const ruler = document.createElement("canvas").getContext("2d")!;

export function chevron(g: Context, x: number, y: number, to: -1 | 1): void {
  g.strokeStyle = INK;
  g.lineWidth = 3;
  g.lineCap = g.lineJoin = "round";
  g.beginPath();
  g.moveTo(x - 3 * to, y - 6);
  g.lineTo(x + 3 * to, y);
  g.lineTo(x - 3 * to, y + 6);
  g.stroke();
}

/** A round wool patch for "back": the kit's patches have square corners. */
export function disc(g: Context, x: number, y: number, down: boolean): void {
  g.save();
  g.shadowColor = "rgba(0,0,0,0.55)";
  g.shadowBlur = down ? 3 : 12;
  g.shadowOffsetY = down ? 1 : 7;
  g.fillStyle = TONES.plum.wool;
  g.beginPath();
  g.arc(x, y, PRESS / 2, 0, Math.PI * 2);
  g.fill();
  g.restore();
  g.save();
  g.strokeStyle = "rgba(232,164,92,0.85)";
  g.lineWidth = 1.1;
  g.setLineDash([4.2, 2.8]);
  g.beginPath();
  g.arc(x, y, PRESS / 2 - 4, 0, Math.PI * 2);
  g.stroke();
  g.restore();
  chevron(g, x - 1, y, -1);
}

/** The amber edge and check mark of the current choice. */
export function chosen(g: Context, y: number, h: number, sink: number): void {
  const right = PAD + CONTENT - 12;
  const middle = y + h / 2 + sink;
  g.fillStyle = g.strokeStyle = AMBER;
  g.beginPath();
  g.roundRect(PAD, y, 7, h, [6, 0, 0, 6]);
  g.fill();
  g.lineWidth = 3;
  g.lineCap = g.lineJoin = "round";
  g.beginPath();
  g.moveTo(right - 15, middle);
  g.lineTo(right - 10, middle + 5);
  g.lineTo(right - 1, middle - 6);
  g.stroke();
}

/** Sizes of everything on the board, decided before it takes its height. */
export function compose(view: View) {
  const titleWidth = CONTENT - (view.back ? PRESS + 10 : 0);
  const title = lines(view.title, TITLE, titleWidth, 2);
  const path = view.path ? lines(view.path, CODE, CONTENT, 3) : [];
  const text = view.text ? lines(view.text, NOTE, CONTENT, 6) : [];
  let y = PAD + Math.max(PRESS, title.length * 25);
  const pathAt = y + 10;
  if (path.length) y = pathAt + path.length * 19;
  const textAt = y + 8;
  if (text.length) y = textAt + text.length * 19;
  const rows = (view.rows ?? []).map((row) => {
    const value = row.running ? t("working") : (row.value ?? "");
    const mark = row.current ? 28 : 0;
    ruler.font = NOTE;
    const right = value
      ? mark + Math.min(150, ruler.measureText(value).width) + (row.running ? 24 : 12)
      : mark;
    const label = lines(row.label, LABEL, CONTENT - 28 - right, 2);
    const note = row.note ? lines(row.note, NOTE, CONTENT - 28 - mark, 4) : [];
    const h = Math.max(PRESS, label.length * 19 + note.length * 18 + 14);
    return { ...row, value, label, note, h, y: 0 };
  });
  if (rows.length) y += 12;
  for (const row of rows) {
    row.y = y;
    y += row.h + GAP;
  }
  if (rows.length) y -= GAP;
  let page: { rows: Block[]; at: number } | undefined;
  if (view.reading) {
    const broken = view.reading.flatMap(({ text, code }, i) => [
      ...(i ? [{ text: "", code: false }] : []),
      ...lines(text, code ? CODE : PROSE, CONTENT - 16).map((line) => ({ text: line, code })),
    ]);
    page = { rows: broken, at: y + 12 };
    y += 12 + WINDOW + GAP + PRESS;
  }
  const choicesAt = y + 16;
  if (view.choices?.length) y = choicesAt + CHOICE;
  const height = y + 16 + PRESS + PAD + 2 * FRAME;
  return { title, text, textAt, path, pathAt, rows, page, choicesAt, height };
}
