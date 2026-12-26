import { light } from "./light";
import { clock, type Spring, spring, step } from "./motion";
import { SCALE_FROM, type ScaleStop } from "./scale";

/** One row: a groove as long as its model can think, the sheet in it ends at the level. */
export interface ScaleRow {
  key: string;
  stops: readonly ScaleStop[];
  /** Where the sheet ends, as a share of the row. */
  at: number;
  chosen: boolean;
  hot: boolean;
}

interface Drawn {
  x: Spring;
  bow: Spring;
  lit: Spring;
}

const RADIUS = 16;
/** The exponent behind `superellipse(1.6)`, the corner of the theme. */
const CORNER = 2 ** 1.6;

const css = (tone: readonly number[], alpha = 1): string =>
  `rgba(${tone.map((value) => Math.round(value * 255)).join(",")},${alpha})`;

/** How far a corner has eaten into the side `y` below the top of a row `height` tall. */
function bite(y: number, height: number): number {
  const d = Math.min(y, height - y);
  if (d >= RADIUS) return 0;
  return RADIUS * (1 - (1 - (1 - d / RADIUS) ** CORNER) ** (1 / CORNER));
}

function sheet(x: number, y: number, width: number, height: number, bow: number) {
  const body = new Path2D();
  const edge = new Path2D();
  for (let i = 0; i <= height; i += 1) body.lineTo(x + bite(i, height), y + i);
  for (let i = height; i >= 0; i -= 1) {
    const right = x + width - bite(i, height) + bow * Math.sin((Math.PI * i) / height) ** 2;
    body.lineTo(right, y + i);
    edge.lineTo(right - 0.75, y + i);
  }
  body.closePath();
  return { body, edge };
}

const WIDTH = { min: 432, max: 700 };
/** What stands beside a name: the logo, the gap to the scale, and the padding of the list. */
const NAME = { left: 46, gap: 18, padding: 18 };
/** The sheet bows out past its row by this much while it moves. */
const OVERHANG = 9;

/** The menu is as wide as its longest model name needs. */
export function scaleWidth(names: readonly string[]): number {
  const ruler = document.createElement("span");
  // The chosen row is the boldest.
  ruler.style.cssText =
    "position:absolute;visibility:hidden;white-space:pre;font-size:14.5px;font-weight:600";
  ruler.textContent = names.join("\n");
  document.body.append(ruler);
  const width = (NAME.left + ruler.offsetWidth + NAME.gap) / SCALE_FROM + NAME.padding;
  ruler.remove();
  return Math.round(Math.max(WIDTH.min, Math.min(WIDTH.max, width)));
}

/** Paints the sheets of the model list, each on the canvas of its own row, so they scroll as one. */
export class ScalePaint {
  #canvases = new Map<string, HTMLCanvasElement>();
  #drawn = new Map<string, Drawn>();
  #rows: readonly ScaleRow[] = [];

  /** Attachment for the canvas of one row. */
  row =
    (key: string) =>
    (node: HTMLCanvasElement): (() => void) => {
      this.#canvases.set(key, node);
      clock.add(this.#frame);
      return () => {
        if (this.#canvases.get(key) !== node) return;
        this.#canvases.delete(key);
        this.#drawn.delete(key);
        if (this.#canvases.size === 0) clock.remove(this.#frame);
      };
    };

  show(rows: readonly ScaleRow[]): void {
    this.#rows = rows;
    clock.wake();
  }

  #frame = (dt: number): boolean => {
    let moving = false;
    for (const row of this.#rows) {
      const canvas = this.#canvases.get(row.key);
      if (canvas) moving = this.#row(canvas, row, dt) || moving;
    }
    return moving;
  };

  #row(canvas: HTMLCanvasElement, row: ScaleRow, dt: number): boolean {
    const wanted = Number(row.chosen || row.hot);
    let own = this.#drawn.get(row.key);
    if (!own) {
      if (!wanted) return false; // a row at rest has nothing but its marks
      own = { x: spring(0), bow: spring(0), lit: spring(1) };
      own.x.v = row.at * (canvas.clientWidth - OVERHANG);
      this.#drawn.set(row.key, own);
    }
    const w = canvas.clientWidth - OVERHANG;
    const h = canvas.clientHeight;
    const g = canvas.getContext("2d");
    if (!g || w <= 0) return false;
    own.x.to = row.at * w;
    own.lit.to = wanted;
    let moving = step(own.x, dt, 520, 34);
    own.bow.to = Math.max(-7, Math.min(7, -own.x.d * 0.016));
    moving = step(own.bow, dt, 900, 17) || moving;
    moving = step(own.lit, dt, 420, 40) || moving;
    if (!wanted && !moving) {
      canvas.width = 0;
      this.#drawn.delete(row.key);
      return false;
    }
    canvas.parentElement?.style.setProperty("--to", `${own.x.v}px`);
    const k = Math.min(2, devicePixelRatio || 1);
    canvas.width = Math.round(canvas.clientWidth * k);
    canvas.height = Math.round(h * k);
    g.setTransform(k, 0, 0, k, 0, 0);
    const end = row.stops.at(-1)?.at ?? SCALE_FROM;
    this.#sheet(g, k, row, own, { x: 0, y: 0, w, h }, end, Math.max(0, Math.min(1, own.lit.v)));
    return moving;
  }

  #sheet(
    g: CanvasRenderingContext2D,
    k: number,
    row: ScaleRow,
    own: Drawn,
    { x, y, w, h }: { x: number; y: number; w: number; h: number },
    end: number,
    lit: number,
  ): void {
    const groove = sheet(x, y, end * w, h, 0).body;
    const { body, edge } = sheet(x, y, own.x.v, h, own.bow.v);
    const tones = light.tones;
    // The sheet and its groove follow the palette.
    const { fill, stroke } = getComputedStyle(g.canvas);
    g.save();
    g.globalAlpha = lit;
    g.fillStyle = stroke;
    g.fill(groove);
    g.save();
    g.clip(groove);
    // Cut in: its upper left rim is in shade.
    g.strokeStyle = stroke;
    g.lineWidth = 2;
    g.stroke(groove);
    g.shadowColor = stroke;
    g.shadowBlur = 9 * k;
    g.shadowOffsetX = 5 * k;
    g.shadowOffsetY = 3 * k;
    g.fillStyle = fill;
    g.fill(body);
    g.restore();
    g.save();
    g.clip(body);
    if (row.chosen) {
      g.fillStyle = css(tones[1]);
      g.fillRect(x, y, w + 9, h);
      const art = light.cloth;
      if (art?.width) g.drawImage(art, 0, 4 * k, art.width, 40 * k, x, y, w + 9, h);
      // Deeper thinking lets more of the light through.
      const deep = (own.x.v / w - SCALE_FROM) / (1 - SCALE_FROM);
      g.fillStyle = `rgba(16,12,26,${0.62 - 0.4 * deep})`;
      g.fillRect(x, y, w + 9, h);
    }
    const rim = g.createLinearGradient(x, y, x, y + h);
    rim.addColorStop(0, "rgba(255,255,255,.3)");
    rim.addColorStop(0.5, "rgba(255,255,255,.07)");
    rim.addColorStop(1, "rgba(0,0,0,.25)");
    g.strokeStyle = rim;
    g.lineWidth = 2;
    g.stroke(body);
    g.restore();
    const tone = row.chosen ? tones[2].map((value) => value * 0.55 + 0.45) : [0.8, 0.79, 0.84];
    const right = x + own.x.v + own.bow.v * 0.6;
    const glow = g.createLinearGradient(right - 30, 0, right, 0);
    glow.addColorStop(0, css(tone, 0));
    glow.addColorStop(0.6, css(tone, row.chosen ? 0.07 : 0.03));
    glow.addColorStop(1, css(tone, row.chosen ? 0.3 : 0.14));
    g.fillStyle = glow;
    g.fill(body);
    // The edge catches the light in the middle and runs out along the corners.
    const run = g.createLinearGradient(0, y, 0, y + h);
    for (const [stop, value] of [
      [0, 0],
      [0.16, 0.25],
      [0.42, 1],
      [0.6, 1],
      [0.86, 0.2],
      [1, 0],
    ] as const) {
      run.addColorStop(stop, css(tone, value * (row.chosen ? 1 : 0.75)));
    }
    g.strokeStyle = run;
    g.lineWidth = 1.5;
    g.stroke(edge);
    g.restore();
  }
}
