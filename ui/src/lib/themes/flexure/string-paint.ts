import type { Rgb } from "./light-gl";

/** One chat that shows on the string. */
export interface Live {
  y: number;
  /** Below 1 the tremble is narrower: chats gathered at the header of a folded group. */
  tight: number;
  need: number;
  wave: number;
  glow: number;
}

export interface StringShape {
  height: number;
  /** Where the string hangs, from the left edge. */
  edge: number;
  /** Width of the canvas. */
  reach: number;
  top: number;
  bottom: number;
  /** Above this line the pocket is scrolled away. */
  ceiling: number;
  /** How far the pocket of the open chat is drawn in, from 0 to 1. */
  dip: number;
  pull: { y: number; by: number };
  /** The tremble that runs along the lower lip of the pocket. */
  ripple: number;
  live: Live[];
  seconds: number;
}

const NEED: Rgb = [240, 180, 91];
const WHITE: Rgb = [255, 255, 255];
/** The pocket stops this far from the window's left side. */
const POCKET_LEFT = 10;
/** How late a bend closes: the same curve as every corner of the theme. */
const CURVE = 0.21;
const STOPS = 90;

const clamp01 = (value: number): number => Math.max(0, Math.min(1, value));
const smooth = (value: number): number => value * value * (3 - 2 * value);
const mix = (a: Rgb, b: Rgb, w: number): Rgb => [
  a[0] + (b[0] - a[0]) * w,
  a[1] + (b[1] - a[1]) * w,
  a[2] + (b[2] - a[2]) * w,
];

/** The string's distance from the left edge at every height, outside the pocket. */
export function stringOffset(shape: StringShape, y: number): number {
  const { edge, top, bottom, dip, live, pull, seconds } = shape;
  let x = edge;
  let swell = 0;
  const middle = (top + bottom) / 2;
  for (const row of live) {
    // Next to the pocket the swell steps aside and gets smaller instead of being cut.
    const above = row.y < middle;
    const inside = row.y > top && row.y < bottom;
    const free = above ? top - 24 - row.y : row.y - bottom - 24;
    const tight = inside ? 0 : dip * clamp01((44 - free) / 34);
    const reach = (y - row.y + (above ? 16 : -16) * tight) / (21 - 9 * tight);
    swell +=
      25 *
      (1 - 0.35 * tight) *
      row.need *
      Math.exp(-(Math.abs(reach) ** 2.4)) *
      (inside ? 1 - dip : 1);
    const spread = (y - row.y) / (27 * row.tight);
    x += 4.6 * row.wave * Math.exp(-spread * spread) * Math.sin((y - row.y) * 0.34 - seconds * 7);
  }
  const drag = (y - pull.y) / 46;
  x += pull.by * Math.exp(-drag * drag);
  // Straight where it turns into the pocket, so neighbours never leave a kink.
  if (dip > 0.1) {
    const away = y < middle ? top - 24 - y : y - bottom - 24;
    x = edge + (x - edge) * smooth(clamp01(away / 18));
  }
  return x + swell;
}

function trace(shape: StringShape): Path2D {
  const { height, edge, top, bottom, dip, ripple, seconds, ceiling } = shape;
  const line = new Path2D();
  const left = edge - dip * (edge - POCKET_LEFT);
  const depth = edge - left;
  line.moveTo(stringOffset(shape, 0), -2);
  if (depth <= 1.5 || bottom <= ceiling - 40) {
    for (let y = 0; y <= height + 4; y += 2) line.lineTo(stringOffset(shape, y), y);
    return line;
  }
  const outer = Math.min(24, depth / 2);
  const inner = Math.min(20, depth / 2, (bottom - top) / 2);
  const q = CURVE;
  for (let y = 0; y < top - outer; y += 2) line.lineTo(stringOffset(shape, y), y);
  line.lineTo(edge, top - outer);
  line.bezierCurveTo(edge, top - outer * q, edge - outer * q, top, edge - outer, top);
  line.lineTo(left + inner, top);
  line.bezierCurveTo(left + inner * q, top, left, top + inner * q, left, top + inner);
  line.lineTo(left, bottom - inner);
  line.bezierCurveTo(left, bottom - inner * q, left + inner * q, bottom, left + inner, bottom);
  const span = depth - outer - inner || 1;
  for (let x = left + inner; x <= edge - outer; x += 3) {
    const wave = Math.sin((x - left) * 0.2 - seconds * 7);
    const y = bottom + 3 * dip * ripple * wave * Math.sin((Math.PI * (x - left - inner)) / span);
    line.lineTo(x, y);
  }
  line.lineTo(edge - outer, bottom);
  line.bezierCurveTo(edge - outer * q, bottom, edge, bottom + outer * q, edge, bottom + outer);
  for (let y = Math.max(0, bottom + outer); y <= height + 4; y += 2)
    line.lineTo(stringOffset(shape, y), y);
  return line;
}

/** Brightness runs down from the light in the header and flares up at live chats. */
function glow(
  context: CanvasRenderingContext2D,
  shape: StringShape,
  accent: Rgb,
): { crisp: CanvasGradient; soft: CanvasGradient } {
  const { height, top, bottom, dip, live } = shape;
  const crisp = context.createLinearGradient(0, 0, 0, height);
  const soft = context.createLinearGradient(0, 0, 0, height);
  for (let i = 0; i <= STOPS; i += 1) {
    const y = (i / STOPS) * height;
    let color = accent;
    let alpha = 0.13 + 0.8 * Math.exp(-((y / 190) ** 2));
    let hum = 0;
    // The open chat is the front sheet: its upper edge faces the light.
    const lip = y < bottom - 6 ? 0.5 * Math.exp(-(((y - top) / 46) ** 2)) : 0.08;
    alpha = Math.max(alpha, 0.13 + dip * lip);
    for (const row of live) {
      const near = Math.exp(-(((y - row.y) / (row.wave ? 32 * row.tight : 32)) ** 2));
      const need = Math.min(1, Math.abs(row.need));
      if (row.need) color = mix(color, NEED, Math.min(1, need * near * 1.5));
      if (row.glow) color = mix(color, WHITE, near * row.glow);
      const loud = Math.max(need, row.wave * 0.95, row.glow * 0.9);
      alpha = Math.max(alpha, near * loud);
      hum = Math.max(hum, near * Math.max(need, row.wave, row.glow * 0.6));
    }
    const rgb = color.map(Math.round).join();
    crisp.addColorStop(i / STOPS, `rgba(${rgb},${clamp01(alpha)})`);
    soft.addColorStop(i / STOPS, `rgba(${rgb},${clamp01(hum * 0.15)})`);
  }
  return { crisp, soft };
}

export function paintString(canvas: HTMLCanvasElement, shape: StringShape, accent: Rgb): void {
  const context = canvas.getContext("2d");
  if (!context) return;
  const k = Math.min(2, devicePixelRatio || 1);
  const width = Math.ceil(shape.reach * k);
  const height = Math.ceil(shape.height * k);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
    canvas.style.width = `${width / k}px`;
    canvas.style.height = `${height / k}px`;
  }
  context.setTransform(k, 0, 0, k, 0, 0);
  context.clearRect(0, 0, shape.reach, shape.height);
  const line = trace(shape);
  const sheet = new Path2D(line);
  sheet.lineTo(-4, shape.height + 4);
  sheet.lineTo(-4, -2);
  sheet.closePath();
  // The canvas carries the sidebar colour of the theme as its text colour.
  context.fillStyle = getComputedStyle(canvas).color;
  context.fill(sheet);
  const { crisp, soft } = glow(context, shape, accent);
  context.lineJoin = "round";
  context.strokeStyle = soft;
  context.lineWidth = 7;
  context.stroke(line);
  context.strokeStyle = crisp;
  context.lineWidth = 1.5;
  context.stroke(line);
}
