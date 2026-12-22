import { createSketch, type SketchPass, type SketchStroke } from "./plan";

export interface SketchColors {
  ink: string;
  accent: string;
}

export interface SketchOptions {
  seed: string;
  aspect: number;
  colors(): SketchColors;
  still: boolean;
}

export interface SketchPlayer {
  resize(width: number, height: number, ratio: number): void;
  /** Lets the picture bleed out of the drawn lines. Resolves when it covers the frame. */
  reveal(image: CanvasImageSource, final: boolean): Promise<void>;
  pause(paused: boolean): void;
  destroy(): void;
}

const REVEAL_MS = { final: 1250, partial: 900 };
const FADE_MS = 1600;
const INK_ALPHA = 0.62;
const GHOST_ALPHA = 0.13;

interface Layer {
  canvas: HTMLCanvasElement;
  context: CanvasRenderingContext2D;
}

interface Bleed {
  image: CanvasImageSource;
  final: boolean;
  elapsed: number;
  strokes: SketchStroke[];
  done: () => void;
}

const smooth = (value: number) => {
  const t = Math.min(1, Math.max(0, value));
  return t * t * (3 - 2 * t);
};

function layer(): Layer {
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas is unavailable");
  return { canvas, context };
}

export function createSketchPlayer(
  canvas: HTMLCanvasElement,
  options: SketchOptions,
): SketchPlayer {
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas is unavailable");
  const next = createSketch(options.seed, options.aspect);
  const drawing = layer();
  const ghost = layer();
  const under = layer();
  const mask = layer();
  let pass: SketchPass = next();
  /** How many points of the current pass are already on the drawing layer. */
  let stroke = 0;
  let point = 0;
  let time = 0;
  let ghostAge = FADE_MS;
  let bleed: Bleed | undefined;
  let frame = 0;
  let last = 0;
  let paused = false;
  let destroyed = false;
  let finished = false;

  const unit = () => Math.min(canvas.width, canvas.height);

  function ink(target: Layer, item: SketchStroke, from: number, to: number): void {
    const size = unit();
    const colors = options.colors();
    target.context.strokeStyle = item.accent ? colors.accent : colors.ink;
    target.context.lineCap = "round";
    for (let i = Math.max(1, from); i < to; i += 1) {
      const a = item.points[i - 1];
      const b = item.points[i];
      if (!a || !b) continue;
      target.context.lineWidth = Math.max(0.6, b.width * size);
      target.context.beginPath();
      target.context.moveTo(a.x * size, a.y * size);
      target.context.lineTo(b.x * size, b.y * size);
      target.context.stroke();
    }
  }

  function advance(): void {
    for (let item = pass.strokes[stroke]; item; item = pass.strokes[stroke]) {
      const local = time - item.start;
      let to = point;
      while (to < item.points.length && (item.points[to]?.at ?? 0) <= local) to += 1;
      if (to > point) ink(drawing, item, point, to);
      point = to;
      if (point < item.points.length) return;
      stroke += 1;
      point = 0;
    }
    if (time >= pass.duration && !options.still) restart();
  }

  function restart(): void {
    // What the previous attempt left behind stays as a faint trace, like an erased line.
    ghost.context.save();
    ghost.context.globalCompositeOperation = "copy";
    ghost.context.drawImage(drawing.canvas, 0, 0);
    ghost.context.restore();
    drawing.context.clearRect(0, 0, canvas.width, canvas.height);
    ghostAge = 0;
    pass = next();
    stroke = 0;
    point = 0;
    time = 0;
  }

  function cover(target: Layer, image: CanvasImageSource): void {
    const { width, height } = target.canvas;
    const source = image as {
      naturalWidth?: number;
      naturalHeight?: number;
      width: number;
      height: number;
    };
    const from = {
      w: source.naturalWidth || source.width,
      h: source.naturalHeight || source.height,
    };
    const scale = Math.max(width / from.w, height / from.h);
    const size = { w: from.w * scale, h: from.h * scale };
    target.context.drawImage(image, (width - size.w) / 2, (height - size.h) / 2, size.w, size.h);
  }

  /** Every drawn line widens into a pool; later lines start later, so the edge has no front. */
  function pools(current: Bleed, progress: number): void {
    const { canvas: field, context: paint } = mask;
    const size = Math.min(field.width, field.height);
    const reach = (Math.hypot(field.width, field.height) / size) * 0.95;
    paint.globalCompositeOperation = "source-over";
    paint.clearRect(0, 0, field.width, field.height);
    paint.strokeStyle = "#000";
    paint.lineCap = "round";
    paint.lineJoin = "round";
    const total = Math.max(1, current.strokes.length - 1);
    for (const [index, item] of current.strokes.entries()) {
      const local = Math.min(1, Math.max(0, progress * 1.34 - (index / total) * 0.34));
      if (local <= 0) continue;
      const own = 0.72 + 0.28 * Math.sin(index * 2.4);
      const pool = local ** 2.1 * reach * own;
      // Paper takes ink unevenly: the pool swells and thins along the line.
      for (let i = 0; i < item.points.length - 1; i += 5) {
        const grain =
          1 + 0.26 * Math.sin(i * 0.23 + index * 1.7) + 0.16 * Math.sin(i * 0.61 + index);
        paint.lineWidth = Math.max(1, (0.008 + pool * grain) * size);
        paint.beginPath();
        for (const at of item.points.slice(i, i + 6)) paint.lineTo(at.x * size, at.y * size);
        paint.stroke();
      }
    }
    const rest = smooth((progress - 0.72) / 0.28);
    if (rest > 0) {
      paint.globalAlpha = rest;
      paint.fillRect(0, 0, field.width, field.height);
      paint.globalAlpha = 1;
    }
  }

  function paint(): void {
    if (!context) return;
    const { width, height } = canvas;
    context.clearRect(0, 0, width, height);
    context.drawImage(under.canvas, 0, 0);
    let lines = 1;
    if (bleed) {
      const progress = bleed.elapsed / (bleed.final ? REVEAL_MS.final : REVEAL_MS.partial);
      pools(bleed, progress);
      const picture = scratch();
      picture.context.globalCompositeOperation = "copy";
      const soft = Math.max(1, unit() * 0.012);
      // Drawn slightly past the frame, so the blur never lets a dark rim in from outside.
      const past = soft * 2.5;
      picture.context.filter = `blur(${soft}px)`;
      picture.context.drawImage(mask.canvas, -past, -past, width + past * 2, height + past * 2);
      picture.context.filter = "none";
      picture.context.globalCompositeOperation = "source-in";
      cover(picture, bleed.image);
      context.drawImage(picture.canvas, 0, 0);
      if (bleed.final) lines = 1 - smooth(progress * 1.5);
    }
    const fade = smooth(ghostAge / FADE_MS);
    context.globalAlpha = lines * (INK_ALPHA + (GHOST_ALPHA - INK_ALPHA) * fade);
    if (context.globalAlpha > 0) context.drawImage(ghost.canvas, 0, 0);
    context.globalAlpha = lines * INK_ALPHA;
    if (context.globalAlpha > 0) context.drawImage(drawing.canvas, 0, 0);
    context.globalAlpha = 1;
  }

  let spare: Layer | undefined;
  function scratch(): Layer {
    spare ??= layer();
    if (spare.canvas.width !== canvas.width || spare.canvas.height !== canvas.height) {
      spare.canvas.width = canvas.width;
      spare.canvas.height = canvas.height;
    }
    return spare;
  }

  function settle(): void {
    if (!bleed) return;
    const current = bleed;
    bleed = undefined;
    cover(under, current.image);
    if (current.final) {
      finished = true;
      drawing.context.clearRect(0, 0, canvas.width, canvas.height);
      ghost.context.clearRect(0, 0, canvas.width, canvas.height);
    }
    current.done();
  }

  function tick(now: number): void {
    frame = 0;
    if (destroyed || paused || finished) return;
    const delta = last ? Math.min(64, now - last) : 16;
    last = now;
    time += delta;
    ghostAge += delta;
    if (!bleed?.final) advance();
    if (bleed) {
      bleed.elapsed += delta;
      if (bleed.elapsed >= (bleed.final ? REVEAL_MS.final : REVEAL_MS.partial)) settle();
    }
    paint();
    schedule();
  }

  function schedule(): void {
    if (!frame && !destroyed && !paused && !finished && !options.still && canvas.width > 0)
      frame = requestAnimationFrame(tick);
  }

  /** Replays the lines already on screen, for a new size or a still picture. */
  function redraw(): void {
    drawing.context.clearRect(0, 0, canvas.width, canvas.height);
    const shown = options.still ? pass.strokes.length : stroke;
    for (const item of pass.strokes.slice(0, shown)) ink(drawing, item, 1, item.points.length);
    const current = options.still ? undefined : pass.strokes[stroke];
    if (current) ink(drawing, current, 1, point);
    paint();
  }

  return {
    resize(width, height, ratio) {
      const w = Math.max(1, Math.round(width * ratio));
      const h = Math.max(1, Math.round(height * ratio));
      if (canvas.width === w && canvas.height === h) return;
      const kept = layer();
      kept.canvas.width = Math.max(1, under.canvas.width);
      kept.canvas.height = Math.max(1, under.canvas.height);
      kept.context.drawImage(under.canvas, 0, 0);
      for (const target of [canvas, drawing.canvas, ghost.canvas, under.canvas]) {
        target.width = w;
        target.height = h;
      }
      mask.canvas.width = Math.max(1, Math.round(w / 3));
      mask.canvas.height = Math.max(1, Math.round(h / 3));
      under.context.drawImage(kept.canvas, 0, 0, w, h);
      redraw();
      schedule();
    },
    reveal(image, final) {
      if (bleed) settle();
      if (options.still || finished) {
        bleed = { image, final, elapsed: 0, strokes: [], done() {} };
        settle();
        paint();
        return Promise.resolve();
      }
      return new Promise((done) => {
        const drawn = pass.strokes.slice(0, Math.max(3, stroke + 1));
        bleed = { image, final, elapsed: 0, strokes: drawn, done };
        schedule();
      });
    },
    pause(value) {
      if (paused === value) return;
      paused = value;
      last = 0;
      schedule();
    },
    destroy() {
      destroyed = true;
      cancelAnimationFrame(frame);
      bleed?.done();
      bleed = undefined;
    },
  };
}
