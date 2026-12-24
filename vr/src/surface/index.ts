/** The one kit for every surface with text: boards, tags, wool buttons and framed pictures. */
import type { Object3D } from "three";
import type { Hand, Touch } from "../contracts";
import { FRAME, type Tone } from "./style";
import { createSurface, type Surface, type SurfaceOptions } from "./surface";

export { type Arrival, createArrival, settle } from "./arrival";
export { frameGeometry, releaseFrame } from "./geometry";
export { felt, fit, input, patch, scrolled, stitch, wrap } from "./paint";
export { createScroller, type Scroller } from "./scroll";
export * from "./style";
export type { ButtonSpec, Look, Paint, Surface, SurfaceOptions } from "./surface";
export { createSurface } from "./surface";
export { woodMaterial } from "./textures";

/** Felt in a walnut frame: notebook, cards, lists, code, the sentences of a scene. Two draw calls. */
export const createBoard = (options: Omit<SurfaceOptions, "look">): Surface =>
  createSurface({ frame: true, ...options, look: "felt" });

/** Felt without a frame, for one or two lines. One draw call. */
export const createTag = (options: Omit<SurfaceOptions, "look" | "frame">): Surface =>
  createSurface({ ...options, look: "tag", frame: false });

export interface PictureOptions {
  /** Width of the picture itself in millimetres; the height follows the crop. */
  width: number;
  image: CanvasImageSource & { width: number; height: number };
  /** Left, top, width, height as fractions. */
  crop?: [number, number, number, number];
  touch?: Touch;
}

/** A screenshot behind a walnut frame, no mat. */
export function createPicture({
  width,
  image,
  crop = [0, 0, 1, 1],
  touch,
}: PictureOptions): Surface {
  const [x, y, w, h] = crop;
  const height = (width * h * image.height) / (w * image.width);
  return createSurface({
    width: width + 2 * FRAME,
    height: height + 2 * FRAME,
    frame: true,
    look: "plain",
    touch,
    paint({ g, w: toW, h: toH }) {
      g.imageSmoothingQuality = "high";
      g.drawImage(
        image,
        x * image.width,
        y * image.height,
        w * image.width,
        h * image.height,
        0,
        0,
        toW,
        toH,
      );
      // The frame's shadow falls on the glassless print.
      const shade = g.createLinearGradient(0, 0, 0, 4);
      shade.addColorStop(0, "rgba(0,0,0,0.4)");
      shade.addColorStop(1, "rgba(0,0,0,0)");
      g.fillStyle = shade;
      g.fillRect(0, 0, toW, 4);
    },
  });
}

export interface ButtonOptions {
  width?: number;
  height?: number;
  label: string;
  note?: string;
  tone?: Tone;
  onPress?(hand: Hand): void;
  onHold?(hand: Hand, seconds: number): void;
  onRelease?(): void;
  touch?: Touch | undefined;
  tap?(): void;
}

export interface Button {
  object: Object3D;
  surface: Surface;
  /** 0 up, 1 pressed flat. Touch does it by itself; this is for keys, voice or a ray. */
  press(depth: number): void;
  progress(value: number): void;
  setLabel(label: string, note?: string): void;
  redraw(): void;
  setSize(width: number, height: number): void;
  dispose(): void;
}

/** A raised wool patch with a stitched edge, 5 mm thick. One draw call. */
export function createButton(options: ButtonOptions): Button {
  let { label, note } = options;
  const surface = createSurface({
    width: options.width ?? 90,
    height: options.height ?? 34,
    look: "bare",
    touch: options.touch,
    ...(options.tap ? { tap: options.tap } : {}),
    paint({ button, w, h }) {
      button({
        id: "button",
        x: 0,
        y: 0,
        w,
        h,
        label,
        ...(note === undefined ? {} : { note }),
        tone: options.tone ?? "plum",
        press: (hand) => options.onPress?.(hand),
        hold: (hand, seconds) => options.onHold?.(hand, seconds),
        release: () => options.onRelease?.(),
      });
    },
  });
  return {
    object: surface.object,
    surface,
    press: (depth) => surface.sink("button", depth),
    progress: (value) => surface.progress("button", value),
    setLabel(next, nextNote) {
      [label, note] = [next, nextNote];
      surface.redraw();
    },
    redraw: surface.redraw,
    setSize: surface.setSize,
    dispose: surface.dispose,
  };
}
