/** A surface that carries text: a canvas, its geometry and what can be touched on it. */
import {
  Box3,
  BufferGeometry,
  CanvasTexture,
  Float32BufferAttribute,
  Group,
  LinearMipmapLinearFilter,
  Mesh,
  MeshBasicMaterial,
  SRGBColorSpace,
  Vector3,
} from "three";
import type { Hand, Touch } from "../contracts";
import { appendSlab, frameGeometry, type Range, type Rect, releaseFrame } from "./geometry";
import { felt, patch } from "./paint";
import { DENSITY, FRAME, PAD, type Tone, whenFonts } from "./style";
import { woodMaterial } from "./textures";

export interface ButtonSpec extends Rect {
  /** With a tone the kit draws the wool patch and it is raised; without, you draw it yourself. */
  tone?: Tone;
  label?: string;
  note?: string;
  /** A raised patch that sinks under the finger; default true when there is a tone. */
  raised?: boolean;
  /** For `progress(id, ...)`. */
  id?: string;
  press?(hand: Hand): void;
  /** Seconds of unbroken contact. */
  hold?(hand: Hand, seconds: number): void;
  release?(): void;
}

export interface Paint {
  /** Scaled so that one unit is one millimetre; origin at the top left of the felt. */
  g: CanvasRenderingContext2D;
  w: number;
  h: number;
  /** Keep content at least this far from the edges. */
  pad: number;
  /** Registers a touchable place; true while it is being pressed. */
  button(button: ButtonSpec): boolean;
}

export type Look =
  /** Plum felt, stitched; set into a walnut frame when `frame` is on. */
  | "felt"
  /** The same felt without a frame, with a folded upper edge. */
  | "tag"
  /** Nothing painted: a picture that fills its frame. */
  | "plain"
  /** Only the patches, nothing behind them. */
  | "bare";

export interface SurfaceOptions {
  /** Outer size in millimetres, frame included. */
  width: number;
  height: number;
  frame?: boolean;
  look?: Look;
  paint(paint: Paint): void;
  touch?: Touch | undefined;
  /** Called the moment a button goes down, for the sound. */
  tap?(): void;
}

export interface Surface {
  /** Centred, facing +z, sized in metres; position and turn it. */
  object: Group;
  /** The front with its patches: what is touched and pointed at. */
  face: Mesh;
  /** Outer size in millimetres. */
  readonly width: number;
  readonly height: number;
  redraw(): void;
  setSize(width: number, height: number): void;
  /** Sinks the patch with this id: 0 up, 1 pressed flat. */
  sink(id: string, depth: number): void;
  /** Lights the patch with this id from the left, for hold to confirm; 0 returns to normal. */
  progress(id: string, value: number): void;
  dispose(): void;
}

const at = new Vector3();

export function createSurface(options: SurfaceOptions): Surface {
  const look = options.look ?? "felt";
  const framed = options.frame ?? false;
  const canvas = document.createElement("canvas");
  const g = canvas.getContext("2d")!;
  const material = new MeshBasicMaterial({
    vertexColors: true,
    toneMapped: false,
    transparent: look === "bare",
    alphaTest: look === "bare" ? 0.02 : 0,
  });
  const face = new Mesh(new BufferGeometry(), material);
  const object = new Group();
  object.add(face);
  let frame: Mesh | undefined;
  let { width, height } = options;
  let inner = { w: 0, h: 0 };
  let buttons: ButtonSpec[] = [];
  /** The buttons as the hands aim at them, rebuilt with every paint. */
  const spots: Box3[] = [];
  let down: ButtonSpec | undefined;
  let held: ButtonSpec | undefined;
  let shape = "";
  let ranges = new Map<string, Range & { rect: Rect }>();
  let flat = new Float32Array();
  const sunk = new Map<string, number>();
  const filled = new Map<string, number>();
  const keyOf = (b: ButtonSpec) => b.id ?? `${b.x},${b.y}`;

  /** Moves and lights the patches as their state asks. */
  const apply = () => {
    const position = face.geometry.getAttribute("position") as Float32BufferAttribute;
    const color = face.geometry.getAttribute("color") as Float32BufferAttribute;
    const base = face.geometry.userData.color as Float32Array;
    for (const [key, { start, end, rect }] of ranges) {
      const depth = (sunk.get(key) ?? 0) * 0.0038;
      const fill = filled.get(key) ?? 0;
      const until = (rect.x + rect.w * fill - inner.w / 2) / 1000;
      for (let i = start; i < end; i++) {
        const z = flat[i * 3 + 2]!;
        position.setZ(i, z > 0.0005 ? Math.max(0.0006, z - depth) : z);
        const light = !fill || position.getX(i) <= until ? 1 : 0.5;
        color.setXYZ(i, base[i * 3]! * light, base[i * 3 + 1]! * light, base[i * 3 + 2]! * light);
      }
    }
    position.needsUpdate = color.needsUpdate = true;
  };

  const build = () => {
    const raised = buttons.filter((b) => b.raised ?? b.tone !== undefined);
    const next = `${inner.w},${inner.h},${raised.map((b) => `${keyOf(b)}:${b.x},${b.y},${b.w},${b.h}`).join(";")}`;
    if (next === shape) return;
    shape = next;
    const lists = {
      position: [] as number[],
      uv: [] as number[],
      color: [] as number[],
      index: [] as number[],
    };
    const { w, h } = inner;
    if (look === "tag") {
      appendSlab(lists, w, h, { x: 0, y: 0, w, h, from: -3.5, to: 0, radius: 8 });
      // The folded upper edge.
      appendSlab(lists, w, h, {
        x: 1.5,
        y: 0,
        w: w - 3,
        h: Math.min(8, h * 0.2),
        from: -0.5,
        to: 2,
        radius: 4,
      });
    } else if (look !== "bare") {
      lists.position.push(
        -w / 2000,
        h / 2000,
        0,
        -w / 2000,
        -h / 2000,
        0,
        w / 2000,
        -h / 2000,
        0,
        w / 2000,
        h / 2000,
        0,
      );
      lists.uv.push(0, 1, 0, 0, 1, 0, 1, 1);
      lists.color.push(1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1);
      lists.index.push(0, 1, 2, 0, 2, 3);
    }
    ranges = new Map(
      raised.map((b) => [
        keyOf(b),
        { ...appendSlab(lists, w, h, { ...b, from: 0, to: 5, radius: 6 }), rect: b },
      ]),
    );
    const geometry = new BufferGeometry();
    geometry.setAttribute("position", new Float32BufferAttribute(lists.position, 3));
    geometry.setAttribute("uv", new Float32BufferAttribute(lists.uv, 2));
    geometry.setAttribute("color", new Float32BufferAttribute(lists.color, 3));
    geometry.setIndex(lists.index);
    geometry.userData.color = Float32Array.from(lists.color);
    flat = Float32Array.from(lists.position);
    face.geometry.dispose();
    face.geometry = geometry;
  };

  const redraw = () => {
    buttons = [];
    g.setTransform(canvas.width / inner.w, 0, 0, canvas.height / inner.h, 0, 0);
    g.clearRect(0, 0, inner.w, inner.h);
    g.textBaseline = "alphabetic";
    g.textAlign = "left";
    if (look === "felt" || look === "tag") felt(g, inner.w, inner.h, framed);
    options.paint({
      g,
      w: inner.w,
      h: inner.h,
      pad: PAD,
      button(button) {
        buttons.push(button);
        if (button.tone)
          patch(g, button.x, button.y, button.w, button.h, button.tone, button.label, button.note);
        return down !== undefined && keyOf(down) === keyOf(button);
      },
    });
    spots.length = buttons.length;
    buttons.forEach((b, i) => {
      spots[i] ??= new Box3();
      const spot = spots[i];
      spot.min.set((b.x - inner.w / 2) / 1000, (inner.h / 2 - b.y - b.h) / 1000, 0);
      const up = (b.raised ?? b.tone !== undefined) ? 0.005 : 0.002;
      spot.max.set(spot.min.x + b.w / 1000, spot.min.y + b.h / 1000, up);
    });
    build();
    apply();
    material.map!.needsUpdate = true;
  };

  const resize = (nextWidth: number, nextHeight: number) => {
    [width, height] = [nextWidth, nextHeight];
    inner = framed ? { w: width - 2 * FRAME, h: height - 2 * FRAME } : { w: width, h: height };
    canvas.width = Math.min(4096, Math.ceil(inner.w * DENSITY));
    canvas.height = Math.min(4096, Math.ceil(inner.h * DENSITY));
    material.map?.dispose();
    const map = new CanvasTexture(canvas);
    map.colorSpace = SRGBColorSpace;
    map.anisotropy = 8;
    map.minFilter = LinearMipmapLinearFilter;
    material.map = map;
    material.needsUpdate = true;
    if (framed) {
      if (frame) releaseFrame(frame.geometry);
      else {
        frame = new Mesh(undefined, woodMaterial());
        object.add(frame);
      }
      frame.geometry = frameGeometry(width, height);
    }
    redraw();
  };

  const release = () => {
    if (held) sunk.delete(keyOf(held));
    held?.release?.();
    const was = held;
    held = down = undefined;
    if (was) redraw();
  };
  const remove = options.touch?.add({
    object: face,
    spots: () => spots,
    press(hand, point) {
      face.worldToLocal(at.copy(point));
      const x = at.x * 1000 + inner.w / 2;
      const y = inner.h / 2 - at.y * 1000;
      const button = buttons.find((b) => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h);
      if (!button) return;
      held = down = button;
      // The answer comes before the action: it sinks, ticks and sounds in this frame.
      sunk.set(keyOf(button), 1);
      hand.haptic(0.4, 20);
      options.tap?.();
      redraw();
      button.press?.(hand);
    },
    hold(hand, seconds) {
      held?.hold?.(hand, seconds);
    },
    release,
  });

  resize(width, height);
  whenFonts(redraw);

  return {
    object,
    face,
    get width() {
      return width;
    },
    get height() {
      return height;
    },
    redraw,
    setSize: resize,
    sink(id, depth) {
      sunk.set(id, depth);
      apply();
    },
    progress(id, value) {
      filled.set(id, Math.min(1, Math.max(0, value)));
      apply();
    },
    dispose() {
      remove?.();
      object.removeFromParent();
      face.geometry.dispose();
      if (frame) releaseFrame(frame.geometry);
      material.map?.dispose();
      material.dispose();
    },
  };
}
