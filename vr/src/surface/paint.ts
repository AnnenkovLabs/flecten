/** Drawing on felt: background, stitch, wool patches, text that fits, the input line. Units are millimetres. */
import {
  AMBER,
  DENSITY,
  FELT,
  INK,
  MONO,
  SANS,
  SOFT,
  STITCH,
  TONES,
  type Tone,
  TYPE,
  WELL,
} from "./style";
import { feltTile } from "./textures";

type Context = CanvasRenderingContext2D;

/** Fibres over whatever colour is already there, at their own size in pixels. */
function fibres(g: Context, x: number, y: number, w: number, h: number): void {
  g.save();
  g.scale(1 / DENSITY, 1 / DENSITY);
  g.fillStyle = g.createPattern(feltTile(), "repeat")!;
  g.fillRect(x * DENSITY, y * DENSITY, w * DENSITY, h * DENSITY);
  g.restore();
}

/** A running stitch just inside the given rectangle. */
export function stitch(
  g: Context,
  x: number,
  y: number,
  w: number,
  h: number,
  color = AMBER,
  radius = 4,
): void {
  g.save();
  g.setLineDash([4.2, 2.8]);
  g.lineCap = "round";
  g.lineWidth = 1.1;
  g.beginPath();
  g.roundRect(x, y, w, h, radius);
  g.strokeStyle = "rgba(0,0,0,0.4)";
  g.translate(0, 0.7);
  g.stroke();
  g.translate(0, -0.7);
  g.strokeStyle = color;
  g.stroke();
  g.restore();
}

/** The felt itself: grain, lamp warmth from above, depth under the frame, and the stitch. */
export function felt(g: Context, w: number, h: number, sunk: boolean): void {
  g.fillStyle = FELT;
  g.fillRect(0, 0, w, h);
  fibres(g, 0, 0, w, h);
  const warm = g.createLinearGradient(0, 0, w * 0.35, h);
  warm.addColorStop(0, "rgba(255,196,140,0.09)");
  warm.addColorStop(1, "rgba(10,6,18,0.2)");
  g.fillStyle = warm;
  g.fillRect(0, 0, w, h);
  if (sunk) {
    // The frame's shadow on the felt set below it.
    for (const [x, y, dx, dy, deep] of [
      [0, 0, 0, 5, 0.55],
      [0, h, 0, -3, 0.28],
      [0, 0, 4, 0, 0.42],
      [w, 0, -3, 0, 0.3],
    ] as const) {
      const shade = g.createLinearGradient(x, y, x + dx, y + dy);
      shade.addColorStop(0, `rgba(0,0,0,${deep})`);
      shade.addColorStop(1, "rgba(0,0,0,0)");
      g.fillStyle = shade;
      g.fillRect(0, 0, w, h);
    }
  }
  if (w > 24 && h > 18) stitch(g, STITCH, STITCH, w - 2 * STITCH, h - 2 * STITCH);
}

/** The top of a raised wool patch, and the shadow it throws on the felt around it. */
export function patch(
  g: Context,
  x: number,
  y: number,
  w: number,
  h: number,
  tone: Tone,
  label?: string,
  note?: string,
): void {
  const { wool, ink } = TONES[tone];
  const radius = Math.min(6, h / 2);
  g.save();
  g.shadowColor = "rgba(0,0,0,0.55)";
  g.shadowBlur = 4 * DENSITY;
  g.shadowOffsetY = 2 * DENSITY;
  g.beginPath();
  g.roundRect(x, y, w, h, radius);
  g.fillStyle = wool;
  g.fill();
  g.restore();
  g.save();
  g.beginPath();
  g.roundRect(x, y, w, h, radius);
  g.clip();
  fibres(g, x, y, w, h);
  const puff = g.createLinearGradient(x, y, x, y + h);
  puff.addColorStop(0, "rgba(255,240,220,0.2)");
  puff.addColorStop(1, "rgba(30,10,20,0.14)");
  g.fillStyle = puff;
  g.fillRect(x, y, w, h);
  // A rounded edge: light along the top, shade along the bottom, so it reads as thick from the front.
  const rim = g.createLinearGradient(x, y, x, y + h);
  rim.addColorStop(0, "rgba(255,244,228,0.7)");
  rim.addColorStop(0.35, "rgba(255,244,228,0)");
  rim.addColorStop(0.65, "rgba(20,6,14,0)");
  rim.addColorStop(1, "rgba(20,6,14,0.55)");
  g.strokeStyle = rim;
  g.lineWidth = 4;
  g.beginPath();
  g.roundRect(x, y, w, h, radius);
  g.stroke();
  g.restore();
  if (h > 14)
    stitch(
      g,
      x + 3,
      y + 3,
      w - 6,
      h - 6,
      tone === "plum" ? "rgba(232,164,92,0.85)" : "rgba(27,26,32,0.55)",
      radius - 2,
    );
  if (label === undefined) return;
  g.fillStyle = ink;
  g.textAlign = "center";
  g.textBaseline = "middle";
  const size = Math.min(TYPE.strong, h * 0.42);
  g.font = `800 ${size}px ${SANS}`;
  g.fillText(fit(g, label, w - 10), x + w / 2, y + h / 2 - (note ? size * 0.45 : -0.3));
  if (note) {
    g.font = `600 ${size * 0.76}px ${SANS}`;
    g.fillText(fit(g, note, w - 10), x + w / 2, y + h / 2 + size * 0.7);
  }
  g.textAlign = "left";
  g.textBaseline = "alphabetic";
}

const OPENING = ["«", "„", "“", "‘", "(", "[", "{", "¿", "¡", "「", "『", "（"];

/** Words with their trailing punctuation and spaces; also splits languages written without spaces. */
function words(line: string): string[] {
  const out: string[] = [];
  let opening = "";
  for (const { segment, isWordLike } of new Intl.Segmenter(undefined, {
    granularity: "word",
  }).segment(line)) {
    // An opening mark goes with what follows; other punctuation stays with the word before it,
    // so no row ends with "«" or starts with a full stop.
    if (OPENING.includes(segment)) opening += segment;
    else if (out.length && !isWordLike && !opening) out[out.length - 1] += segment;
    else {
      out.push(opening + segment);
      opening = "";
    }
  }
  return opening ? [...out, opening] : out;
}

/** Lines that fit `width` in the current font; a word longer than a line is cut; `limit` ends with an ellipsis. */
export function wrap(g: Context, text: string, width: number, limit = 99): string[] {
  const rows: string[] = [];
  for (const line of text.split("\n")) {
    let row = "";
    for (const word of words(line)) {
      if (row && g.measureText((row + word).trimEnd()).width > width) {
        rows.push(row.trimEnd());
        row = "";
      }
      row += word;
      while (g.measureText(row.trimEnd()).width > width && row.length > 1) {
        let cut = 1;
        for (let high = row.length - 1; cut < high; ) {
          const middle = (cut + high + 1) >> 1;
          if (g.measureText(row.slice(0, middle)).width <= width) cut = middle;
          else high = middle - 1;
        }
        rows.push(row.slice(0, cut));
        row = row.slice(cut);
      }
    }
    rows.push(row.trimEnd());
  }
  if (rows.length > limit) {
    rows.length = limit;
    rows[limit - 1] = fit(g, `${rows[limit - 1]}…`, width);
  }
  return rows;
}

/** One line shortened with an ellipsis. */
export function fit(g: Context, text: string, width: number): string {
  if (g.measureText(text).width <= width) return text;
  let end = text.length;
  while (end > 1 && g.measureText(`${text.slice(0, end)}…`).width > width) end--;
  return `${text.slice(0, end)}…`;
}

export interface Input {
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
  /** Index of the cursor in `text`. */
  caret: number;
  placeholder?: string;
  size?: number;
  mono?: boolean;
}

/** A sunk field with the typed line and an amber cursor; long text slides so the cursor stays in view. */
export function input(
  g: Context,
  { x, y, w, h, text, caret, placeholder, size = TYPE.body, mono }: Input,
): void {
  g.save();
  g.beginPath();
  g.roundRect(x, y, w, h, 4);
  g.fillStyle = WELL;
  g.fill();
  g.strokeStyle = "rgba(246,234,214,0.14)";
  g.lineWidth = 0.6;
  g.stroke();
  g.clip();
  g.font = `600 ${size}px ${mono ? MONO : SANS}`;
  g.textBaseline = "middle";
  const room = w - 10;
  const before = g.measureText(text.slice(0, caret)).width;
  const slide = Math.max(0, before - room);
  g.fillStyle = text ? INK : SOFT;
  g.fillText(text || (placeholder ?? ""), x + 5 - slide, y + h / 2);
  g.fillStyle = AMBER;
  g.fillRect(x + 5 + before - slide, y + h / 2 - size * 0.65, 1.2, size * 1.3);
  g.restore();
}

/** Draws inside a window that has been scrolled down by `offset`. */
export function scrolled(
  g: Context,
  x: number,
  y: number,
  w: number,
  h: number,
  offset: number,
  draw: () => void,
): void {
  g.save();
  g.beginPath();
  g.rect(x, y, w, h);
  g.clip();
  g.translate(0, -offset);
  draw();
  g.restore();
}
