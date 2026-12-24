import type { BrowserDrawing, BrowserMark } from "../../../../shared/browser";
import { arrowHeadPoints } from "../image-editor/geometry";

export type Tool = BrowserMark["kind"];
export type Colour = BrowserMark["colour"];
type Point = BrowserMark["points"][number];

/** What the agent sees, so these are fixed and not theme colours. */
export const COLOURS: Record<Colour, string> = {
  red: "#e5484d",
  blue: "#2f6fed",
  green: "#1a9e55",
};

/** Sizes are CSS pixels of the page: a mark keeps its weight on any picture. */
const LINE = 3;
const EDGE = 1;
const HEAD = 14;
const FONT = 18;

export const TOOL_KEYS: Record<Tool, string> = { pen: "P", arrow: "A", box: "B", text: "T" };

/** What the person draws on the still picture of a paused page. */
export interface Drawing {
  /** The page without marks, a JPEG in base64 at the page's own size. */
  picture: string;
  marks: BrowserMark[];
  tool: Tool;
  colour: Colour;
  /** What should change, in the person's words. */
  text: string;
  /** The person pressed Escape with marks on the picture. */
  asking: boolean;
  sending: boolean;
}

export const newDrawing = (picture: string): Drawing => ({
  picture,
  marks: [],
  tool: "pen",
  colour: "red",
  text: "",
  asking: false,
  sending: false,
});

export const hasDrawing = (drawing: Pick<Drawing, "marks" | "text">): boolean =>
  drawing.marks.length > 0 || drawing.text.trim().length > 0;

export const startMark = (kind: Tool, colour: Colour, at: Point): BrowserMark => ({
  kind,
  colour,
  points: [at],
});

/** The pen collects the way the pointer went; an arrow and a box only keep both ends. */
export function extendMark(mark: BrowserMark, to: Point): BrowserMark {
  const [first] = mark.points;
  const last = mark.points.at(-1);
  if (!first || !last) return mark;
  if (mark.kind !== "pen") return { ...mark, points: [first, to] };
  if (mark.points.length >= 2_000 || Math.hypot(to.x - last.x, to.y - last.y) < 2) return mark;
  return { ...mark, points: [...mark.points, to] };
}

/** A press without a drag draws a dot with the pen and nothing with a shape. */
export function keepsMark(mark: BrowserMark): boolean {
  if (mark.kind === "pen") return true;
  if (mark.kind === "text") return Boolean(mark.text?.trim());
  const [from, to] = mark.points;
  return Boolean(from && to && Math.hypot(to.x - from.x, to.y - from.y) >= 6);
}

/** The lines a mark is made of; an arrow's second one is its head. */
export function markLines(mark: BrowserMark): Point[][] {
  const [from, to] = mark.points;
  if (!from || mark.kind === "text") return [];
  if (mark.kind === "pen") {
    // A line of no length is not painted, so a dot gets a hair of one.
    return [mark.points.length > 1 ? mark.points : [from, { x: from.x + 0.1, y: from.y }]];
  }
  if (!to) return [];
  if (mark.kind === "box")
    return [[from, { x: to.x, y: from.y }, to, { x: from.x, y: to.y }, from]];
  const head = arrowHeadPoints(from, to, HEAD);
  return head
    ? [
        [from, to],
        [...head, head[0]],
      ]
    : [[from, to]];
}

type Pen = Pick<
  CanvasRenderingContext2D,
  | "save"
  | "restore"
  | "scale"
  | "beginPath"
  | "moveTo"
  | "lineTo"
  | "stroke"
  | "fill"
  | "strokeText"
  | "fillText"
  | "lineWidth"
  | "lineCap"
  | "lineJoin"
  | "strokeStyle"
  | "fillStyle"
  | "font"
  | "textBaseline"
>;

/** Paints the marks with a thin white edge, `scale` picture pixels to a page pixel. */
export function paintMarks(pen: Pen, marks: readonly BrowserMark[], scale: number): void {
  pen.save();
  pen.scale(scale, scale);
  pen.lineCap = "round";
  pen.lineJoin = "round";
  for (const mark of marks) {
    const colour = COLOURS[mark.colour];
    const [at] = mark.points;
    if (mark.kind === "text" && at) {
      pen.font = `600 ${FONT}px system-ui, sans-serif`;
      pen.textBaseline = "top";
      pen.strokeStyle = "#fff";
      pen.lineWidth = EDGE * 4;
      pen.strokeText(mark.text ?? "", at.x, at.y);
      pen.fillStyle = colour;
      pen.fillText(mark.text ?? "", at.x, at.y);
      continue;
    }
    const lines = markLines(mark);
    for (const [style, width] of [
      ["#fff", LINE + 2 * EDGE],
      [colour, LINE],
    ] as const) {
      pen.strokeStyle = style;
      pen.lineWidth = width;
      for (const [start, ...rest] of lines) {
        if (!start) continue;
        pen.beginPath();
        pen.moveTo(start.x, start.y);
        for (const point of rest) pen.lineTo(point.x, point.y);
        pen.stroke();
      }
    }
    if (mark.kind === "arrow" && lines[1]) {
      pen.fillStyle = colour;
      pen.beginPath();
      for (const point of lines[1]) pen.lineTo(point.x, point.y);
      pen.fill();
    }
  }
  pen.restore();
}

export async function loadPicture(picture: string): Promise<ImageBitmap> {
  const bytes = Uint8Array.from(atob(picture), (char) => char.charCodeAt(0));
  return createImageBitmap(new Blob([bytes], { type: "image/jpeg" }));
}

/** Draws the picture and its marks on a canvas of the picture's own size. */
export function renderDrawing(
  canvas: HTMLCanvasElement,
  picture: ImageBitmap,
  marks: readonly BrowserMark[],
  pageWidth: number,
): void {
  const pen = canvas.getContext("2d");
  if (!pen) return;
  canvas.width = picture.width;
  canvas.height = picture.height;
  pen.drawImage(picture, 0, 0);
  paintMarks(pen, marks, picture.width / pageWidth);
}

/** What goes to the runtime: the page with the marks on it, the marks, and the words. */
export async function composeDrawing(drawing: Drawing, pageWidth: number): Promise<BrowserDrawing> {
  const canvas = document.createElement("canvas");
  const picture = await loadPicture(drawing.picture);
  renderDrawing(canvas, picture, drawing.marks, pageWidth);
  picture.close();
  return {
    picture: canvas.toDataURL("image/jpeg", 0.9).replace("data:image/jpeg;base64,", ""),
    // Plain copies: the reactive ones cannot cross to the runtime.
    marks: drawing.marks.map((mark) => ({
      ...mark,
      points: mark.points.map(({ x, y }) => ({ x, y })),
    })),
    text: drawing.text,
  };
}

/** What a key press means while drawing; `typing` is a press inside a text field. */
export function drawKey(
  event: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey">,
  typing: boolean,
): Tool | "undo" | "continue" | "escape" | null {
  const command = event.ctrlKey || event.metaKey;
  if (event.key === "Escape") return "escape";
  if (command && event.key === "Enter") return "continue";
  if (typing || event.altKey) return null;
  // The physical key, so that another keyboard layout keeps the shortcuts.
  if (command) return event.code === "KeyZ" ? "undo" : null;
  const tools = Object.entries(TOOL_KEYS) as [Tool, string][];
  return tools.find(([, letter]) => event.code === `Key${letter}`)?.[0] ?? null;
}
