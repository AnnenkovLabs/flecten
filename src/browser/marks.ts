import type { BrowserDrawing, BrowserMark } from "../../shared/browser";
import { type Box, INTERACTIVE, type OutlineLine } from "./outline";

/** Which elements of a page the person's marks are about. */

const MOST = 8;
/** An arrow often stops short of what it points at. */
const REACH = 48;
const STEP = 4;

type Point = BrowserMark["points"][number];
type Element = OutlineLine & { box: Box };

const around = (points: readonly Point[]): Box => {
  const xs = points.map((point) => point.x);
  const ys = points.map((point) => point.y);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  return { x, y, width: Math.max(...xs) - x, height: Math.max(...ys) - y };
};

const distance = (from: Point, box: Box) =>
  Math.hypot(
    Math.max(box.x - from.x, 0, from.x - box.x - box.width),
    Math.max(box.y - from.y, 0, from.y - box.y - box.height),
  );

const area = (box: Box) => box.width * box.height;

const covers = (outer: Box, inner: Box) =>
  outer.x <= inner.x &&
  outer.y <= inner.y &&
  outer.x + outer.width >= inner.x + inner.width &&
  outer.y + outer.height >= inner.y + inner.height;

/** At least most of the element lies inside. */
function inside(element: Box, box: Box): boolean {
  const width = Math.min(element.x + element.width, box.x + box.width) - Math.max(element.x, box.x);
  const height =
    Math.min(element.y + element.height, box.y + box.height) - Math.max(element.y, box.y);
  return Math.max(0, width) * Math.max(0, height) >= 0.6 * area(element);
}

/** The smallest element at the point, or the nearest one. */
function at(point: Point, elements: readonly Element[]): Element[] {
  const [best] = elements
    .map((element) => ({ element, away: distance(point, element.box) }))
    .filter(({ away }) => away <= REACH)
    .sort((a, b) => a.away - b.away || area(a.element.box) - area(b.element.box));
  return best ? [best.element] : [];
}

function crossed(points: readonly Point[], elements: readonly Element[]): Element[] {
  const path = points.flatMap((point, index) => {
    const next = points[index + 1];
    if (!next) return [point];
    const parts = Math.ceil(Math.hypot(next.x - point.x, next.y - point.y) / STEP) || 1;
    return Array.from({ length: parts }, (_, part) => ({
      x: point.x + ((next.x - point.x) * part) / parts,
      y: point.y + ((next.y - point.y) * part) / parts,
    }));
  });
  const hit = elements.filter((element) => path.some((p) => distance(p, element.box) === 0));
  // What merely holds another crossed element is its surroundings.
  return hit.filter(
    (element) => !hit.some((other) => other !== element && covers(element.box, other.box)),
  );
}

/** A stroke that ends about where it began circles something. */
function closed(points: readonly Point[]): boolean {
  const first = points[0];
  const last = points.at(-1);
  if (!first || !last || points.length < 8) return false;
  const box = around(points);
  const size = Math.hypot(box.width, box.height);
  return size > 30 && Math.hypot(last.x - first.x, last.y - first.y) <= 0.25 * size;
}

export function underMark(mark: BrowserMark, lines: readonly OutlineLine[]): OutlineLine[] {
  const elements = lines.filter(
    (line): line is Element =>
      line.box !== undefined &&
      area(line.box) > 0 &&
      line.ref !== undefined &&
      (line.named || line.said === true || INTERACTIVE.has(line.role)),
  );
  const first = mark.points[0];
  const last = mark.points.at(-1);
  if (!first || !last) return [];
  if (mark.kind === "arrow") return at(last, elements);
  if (mark.kind === "text") return at(first, elements);
  if (mark.kind === "box" || closed(mark.points)) {
    const box = around(mark.points);
    const held = elements.filter((element) => inside(element.box, box));
    // A box drawn inside one large element is about that element.
    return held.length
      ? held
      : at({ x: box.x + box.width / 2, y: box.y + box.height / 2 }, elements);
  }
  return crossed(mark.points, elements);
}

const AIM: Record<BrowserMark["kind"], string> = {
  box: "around",
  arrow: "pointing at",
  pen: "drawn over",
  text: "written at",
};

/** One line per mark, with the elements as `browser_look` shows them. */
export function describeMarks(
  marks: BrowserDrawing["marks"],
  lines: readonly OutlineLine[],
): string {
  return marks
    .map((mark, index) => {
      const found = underMark(mark, lines);
      const shown = found.slice(0, MOST).map((line) => line.text.slice(2));
      if (found.length > MOST) shown.push(`${found.length - MOST} more`);
      const what = shown.length ? shown.join("; ") : "no element of the page";
      return `${index + 1}. ${mark.colour} ${mark.kind} ${AIM[mark.kind]}: ${what}`;
    })
    .join("\n");
}
