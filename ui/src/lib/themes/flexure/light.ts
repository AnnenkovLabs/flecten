import { reducedMotion } from "../../media.svelte";
import { hexToRgb, mixHex } from "../color-math";
import { createLightPaint, type LightPaint, type Rgb, type Tones } from "./light-gl";
import { clock } from "./motion";

/** Deep, body, crest and the accent taken from them. */
export type Palette = readonly [deep: string, body: string, crest: string, accent: string];

/** What a press on the main button does; each has a light of its own. */
export type SendAct = "idle" | "send" | "queue" | "stop" | "voice";

export const ACT_LIGHT: Record<SendAct, Palette | null> = {
  idle: null,
  send: null,
  queue: ["#02231f", "#0f7f78", "#d3fff0", "#4fc9bd"],
  stop: ["#3b0912", "#cd3b4a", "#ffd9c2", "#ef7f88"],
  voice: ["#04251a", "#218a55", "#e9ffc9", "#6fd39a"],
};

/** The light of a colour the person picked for the theme. */
export function paletteOf(accent: string): Palette {
  return [
    mixHex(accent, "#04020c", 0.2),
    mixHex(accent, "#1a0a4a", 0.72),
    mixHex(accent, "#ffe9d8", 0.3),
    accent,
  ];
}

export const DEPTH = { closed: 104, open: 440 } as const;
/** The button is small, so one fixed picture is enough for every screen density. */
export const BUTTON_PX = 108;

const unit = (hex: string): Rgb => {
  const { r, g, b } = hexToRgb(hex);
  return [r / 255, g / 255, b / 255];
};
const tonesOf = (palette: Palette): Tones => [unit(palette[0]), unit(palette[1]), unit(palette[2])];

/** Moves the colours toward their goal. Returns whether they still change. */
function blend(now: Tones, goal: Tones, share: number): boolean {
  let moving = false;
  now.forEach((tone, i) => {
    for (const j of [0, 1, 2] as const) {
      const to = goal[i]?.[j] ?? 0;
      if (Math.abs(to - tone[j]) > 0.004) moving = true;
      tone[j] += (to - tone[j]) * share;
    }
  });
  return moving;
}

/** One folded light for the whole window: the header, the send button and the model scale share it. */
class Light {
  /** Current colours of the place, for whatever is painted from the same cloth. */
  readonly tones: Tones = tonesOf(paletteOf("#b7a1e8"));
  /** The header picture; the model scale cuts its sheet from it. */
  cloth: HTMLCanvasElement | undefined;
  /** Agents at work move the cloth; at rest it lies still and costs nothing. */
  working = false;
  #goal = tonesOf(paletteOf("#b7a1e8"));
  #act: Tones | null = null;
  #button: Tones = structuredClone(this.tones);
  #buttonCanvas: HTMLCanvasElement | undefined;
  #depth: number = DEPTH.closed;
  #depthGoal: number = DEPTH.closed;
  #time = 3;
  #paint: LightPaint | null | undefined;
  #accent: Rgb = [183, 161, 232];

  get accent(): Rgb {
    return this.#accent;
  }

  tint(palette: Palette): void {
    this.#goal = tonesOf(palette);
    const { r, g, b } = hexToRgb(palette[3]);
    this.#accent = [r, g, b];
    clock.wake();
  }

  act(act: SendAct): void {
    const own = ACT_LIGHT[act];
    this.#act = own && tonesOf(own);
    clock.wake();
  }

  depth(value: number): void {
    this.#depthGoal = value;
    clock.wake();
  }

  /** Attachment for the canvas behind the sidebar header. */
  header = (node: HTMLCanvasElement): (() => void) => {
    this.cloth = node;
    const observer = new ResizeObserver(clock.wake);
    observer.observe(node);
    clock.add(this.#frame);
    return () => {
      observer.disconnect();
      if (this.cloth === node) this.cloth = undefined;
      this.#leave();
    };
  };

  /** Attachment for the canvas inside the send button. */
  button = (node: HTMLCanvasElement): (() => void) => {
    node.width = BUTTON_PX;
    node.height = BUTTON_PX;
    this.#buttonCanvas = node;
    clock.add(this.#frame);
    return () => {
      if (this.#buttonCanvas === node) this.#buttonCanvas = undefined;
      this.#leave();
    };
  };

  #leave(): void {
    if (!this.cloth && !this.#buttonCanvas) clock.remove(this.#frame);
  }

  #frame = (dt: number): boolean => {
    const still = reducedMotion.current;
    if (this.working && !still) this.#time += dt * 1.1;
    const share = (rate: number): number => (still ? 1 : 1 - Math.exp(-dt * rate));
    let moving = Math.abs(this.#depthGoal - this.#depth) > 0.3;
    this.#depth += (this.#depthGoal - this.#depth) * share(7);
    moving = blend(this.tones, this.#goal, share(7)) || moving;
    moving = blend(this.#button, this.#act ?? this.#goal, share(11)) || moving;
    this.#draw();
    return !still && (moving || this.working);
  };

  #draw(): void {
    if (this.#paint === undefined) this.#paint = createLightPaint();
    const button = this.#buttonCanvas?.getContext("2d");
    const cloth = this.cloth;
    const k = Math.min(2, devicePixelRatio || 1);
    const width = Math.round((cloth?.clientWidth ?? 0) * k);
    const height = Math.round((cloth?.clientHeight ?? 0) * k);
    if (!this.#paint) {
      if (button) this.#flat(button, BUTTON_PX, BUTTON_PX, this.#button);
      if (cloth && width > 8) this.#sized(cloth, width, height, this.tones);
      return;
    }
    const { canvas } = this.#paint;
    this.#paint.resize(Math.max(BUTTON_PX, width), Math.max(BUTTON_PX, height));
    if (button) {
      this.#paint.button(BUTTON_PX, this.#button, this.#time);
      const from = canvas.height - BUTTON_PX;
      button.drawImage(canvas, 0, from, BUTTON_PX, BUTTON_PX, 0, 0, BUTTON_PX, BUTTON_PX);
    }
    if (!cloth || width <= 8) return;
    if (cloth.width !== width || cloth.height !== height) {
      cloth.width = width;
      cloth.height = height;
    }
    const target = cloth.getContext("2d");
    this.#paint.cloth(width, height, this.tones, this.#time, this.#depth, k);
    target?.clearRect(0, 0, width, height);
    target?.drawImage(canvas, 0, canvas.height - height, width, height, 0, 0, width, height);
  }

  #sized(node: HTMLCanvasElement, width: number, height: number, tones: Tones): void {
    node.width = width;
    node.height = height;
    const context = node.getContext("2d");
    if (context) this.#flat(context, width, height * (this.#depth / DEPTH.open), tones);
  }

  /** Without WebGL: the same colours as one soft gradient. */
  #flat(context: CanvasRenderingContext2D, width: number, height: number, tones: Tones): void {
    const [r, g, b] = tones[1].map((value) => Math.round(value * 255));
    const fill = context.createLinearGradient(0, 0, 0, height);
    fill.addColorStop(0, `rgb(${r},${g},${b})`);
    fill.addColorStop(1, `rgba(${r},${g},${b},0)`);
    context.fillStyle = fill;
    context.fillRect(0, 0, width, height);
  }
}

export const light = new Light();
