/// <reference lib="dom" />
import { flushSync } from "svelte";
import type { ThemeId } from "../../../../shared/theme";
import { prefersReducedMotion } from "../motion";

/** How a change of colours is shown. With `arrive` the theme comes in its own manner, without it a short blend. */
export interface ThemeLook {
  arrive?: ThemeId;
  /** What the person acted on. Without it the theme comes from its own edge of the window. */
  from?: Element | undefined;
}

interface Arrival {
  /** `bloom` is a soft ellipse around the point, `band` two straight fronts leaving it at `angle`. */
  front: "bloom" | "band";
  angle: number;
  /** Width of the soft edge of a band, px. The bloom's edge grows with its radius. */
  soft: number;
  duration: number;
  /** Where it starts without a point, as fractions of the window. */
  edge: readonly [number, number];
  /** Light in the theme's accent along the front; its colours are in themes/transition.css. */
  light: boolean;
}

export const THEME_ARRIVALS: Record<ThemeId, Arrival> = {
  // Iris: light falls from above, a thin violet seam runs ahead of the graphite.
  default: { front: "bloom", angle: 0, soft: 0, duration: 680, edge: [0.5, 0], light: true },
  // One clean, quiet wipe.
  minimalism: { front: "band", angle: 90, soft: 96, duration: 580, edge: [0, 0.5], light: false },
  // A slanted pane of glass whose edges split the light.
  "obsidian-prism": {
    front: "band",
    angle: 112,
    soft: 64,
    duration: 740,
    edge: [1, 0],
    light: true,
  },
  // The string sweeps across the window from the side it hangs on.
  flexure: { front: "band", angle: 90, soft: 40, duration: 700, edge: [0, 0.5], light: true },
};

/** The ellipse of the bloom is this much wider than tall, and solid up to this share of its radius. */
const STRETCH = 1.35;
const SOLID = 0.68;
const EASING = "cubic-bezier(0.55, 0.05, 0.25, 1)";
const HURRY_MS = 90;

export interface FrontGeometry {
  /** Position of the origin along the band's gradient line, px. */
  at: number;
  /** Final size of the front, at which the whole window shows the new theme. */
  end: number;
}

export function frontGeometry(
  theme: ThemeId,
  x: number,
  y: number,
  width: number,
  height: number,
): FrontGeometry {
  const { front, angle, soft } = THEME_ARRIVALS[theme];
  if (front === "bloom") {
    const far = Math.hypot(Math.max(x, width - x) / STRETCH, Math.max(y, height - y));
    return { at: 0, end: Math.ceil(far / SOLID) };
  }
  // CSS measures a linear gradient along its own line through the centre of the box.
  const radians = (angle * Math.PI) / 180;
  const dx = Math.sin(radians);
  const dy = -Math.cos(radians);
  const length = Math.abs(width * dx) + Math.abs(height * dy);
  const at = (x - width / 2) * dx + (y - height / 2) * dy + length / 2;
  return { at: Math.round(at), end: Math.ceil(Math.max(at, length - at) + soft) };
}

interface Batch {
  changes: Array<() => void>;
  look: ThemeLook;
  point: { x: number; y: number } | undefined;
}

let waiting: Batch | null = null;
let hurry: (() => void) | null = null;

/**
 * Runs `apply` under a picture of the old look. Changes made before the picture is taken join it;
 * a change made while a front is still moving hurries it to the end and starts from there.
 */
export function changeTheme(apply: () => void, look?: ThemeLook): void {
  const rect = look?.from?.getBoundingClientRect();
  const point = rect && { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  if (waiting) {
    waiting.changes.push(apply);
    if (look && (look.arrive || !waiting.look.arrive)) {
      waiting.look = look;
      waiting.point = point;
    }
    return;
  }
  const pictures =
    typeof document !== "undefined" &&
    typeof document.startViewTransition === "function" &&
    document.visibilityState === "visible";
  if (!look || !pictures) {
    apply();
    return;
  }
  waiting = { changes: [apply], look, point };
  if (hurry) hurry();
  else start();
}

function start(): void {
  const root = document.documentElement;
  const animations: Animation[] = [];
  let batch: Batch | null = null;
  let light: HTMLElement | null = null;
  let hurried = false;

  const rush = (animation: Animation): void => {
    const left =
      Number(animation.effect?.getComputedTiming().duration) - Number(animation.currentTime ?? 0);
    animation.updatePlaybackRate(Math.max(1, left / HURRY_MS));
  };

  const transition = document.startViewTransition(() => {
    batch = waiting;
    waiting = null;
    if (!batch) return;
    // Hover and focus transitions must not fade the new colours in after the picture is taken.
    root.dataset.themeStill = "";
    for (const change of batch.changes) change();
    const theme = prefersReducedMotion() ? undefined : batch.look.arrive;
    const arrival = theme && THEME_ARRIVALS[theme];
    root.dataset.themeFront = arrival ? arrival.front : "blend";
    if (arrival) {
      const { innerWidth: width, innerHeight: height } = window;
      const { x, y } = batch.point ?? {
        x: width * arrival.edge[0],
        y: height * arrival.edge[1],
      };
      const { at } = frontGeometry(theme, x, y, width, height);
      root.style.setProperty("--theme-x", `${Math.round(x)}px`);
      root.style.setProperty("--theme-y", `${Math.round(y)}px`);
      root.style.setProperty("--theme-at", `${at}px`);
      root.style.setProperty("--theme-angle", `${arrival.angle}deg`);
      root.style.setProperty("--theme-soft", `${arrival.soft}px`);
      if (arrival.light) {
        light = document.createElement("div");
        light.className = "theme-front-light";
        light.setAttribute("aria-hidden", "true");
        document.body.append(light);
      }
    }
    flushSync();
  });

  const animate = (
    pseudoElement: string,
    frames: PropertyIndexedKeyframes | Keyframe[],
    duration: number,
    easing: string,
  ): void => {
    animations.push(root.animate(frames, { pseudoElement, duration, easing, fill: "both" }));
  };

  void transition.ready.then(
    () => {
      delete root.dataset.themeStill;
      if (!batch) return;
      const theme = root.dataset.themeFront === "blend" ? undefined : batch.look.arrive;
      if (!theme) {
        animate(
          "::view-transition-new(root)",
          { opacity: [0, 1] },
          prefersReducedMotion() ? 120 : 220,
          "ease",
        );
      } else {
        const { innerWidth: width, innerHeight: height } = window;
        const { x, y } = batch.point ?? {
          x: width * THEME_ARRIVALS[theme].edge[0],
          y: height * THEME_ARRIVALS[theme].edge[1],
        };
        const { end } = frontGeometry(theme, x, y, width, height);
        const { duration } = THEME_ARRIVALS[theme];
        const grow = { "--theme-front": ["0px", `${end}px`] };
        animate("::view-transition-new(root)", grow, duration, EASING);
        if (light) {
          animate("::view-transition-group(theme-front)", grow, duration, EASING);
          animate(
            "::view-transition-group(theme-front)",
            [
              { opacity: 0 },
              { opacity: 0.2, offset: 0.16 },
              { opacity: 1, offset: 0.4 },
              { opacity: 1, offset: 0.6 },
              { opacity: 0, offset: 0.92 },
              { opacity: 0 },
            ],
            duration,
            "linear",
          );
        }
      }
      if (hurried) animations.forEach(rush);
    },
    () => undefined,
  );

  hurry = () => {
    hurried = true;
    animations.forEach(rush);
  };

  // Chromium gives no hit testing under a transition: a press or a wheel ends the front at once,
  // and the press that landed on nothing is handed to what is under it.
  // ponytail: the press comes back as focus and click only; a drag or a caret placement inside those
  // last 90 ms is lost. Scoped view transitions that keep hit testing would remove this.
  const press = (down: PointerEvent): void => {
    if (down.target !== root || down.button !== 0) return;
    down.preventDefault();
    hurry?.();
    window.addEventListener(
      "pointerup",
      (up) => {
        if (Math.hypot(up.clientX - down.clientX, up.clientY - down.clientY) > 8) return;
        void transition.finished.then(() => click(up.clientX, up.clientY));
      },
      { once: true, capture: true },
    );
  };
  const wheel = (): void => hurry?.();
  window.addEventListener("pointerdown", press, true);
  window.addEventListener("wheel", wheel, { capture: true, passive: true });

  const done = (): void => {
    window.removeEventListener("pointerdown", press, true);
    window.removeEventListener("wheel", wheel, true);
    // A filling animation outlives its pseudo-element and would paint the next one.
    for (const animation of animations) animation.cancel();
    light?.remove();
    delete root.dataset.themeStill;
    delete root.dataset.themeFront;
    for (const name of ["x", "y", "at", "angle", "soft"])
      root.style.removeProperty(`--theme-${name}`);
    hurry = null;
    if (waiting) start();
  };
  void transition.finished.then(done, done);
}

function click(x: number, y: number): void {
  const hit = document.elementFromPoint(x, y);
  if (!hit) return;
  hit
    .closest<HTMLElement>("button, a[href], input, textarea, select, [tabindex], [contenteditable]")
    ?.focus({ preventScroll: true });
  hit.dispatchEvent(
    new MouseEvent("click", {
      bubbles: true,
      cancelable: true,
      composed: true,
      clientX: x,
      clientY: y,
    }),
  );
}
