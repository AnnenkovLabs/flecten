import {
  clamp,
  clampPan,
  type FitLayout,
  MAX_ZOOM,
  MIN_ZOOM,
  type Point,
  type Rect,
  type RotationDegrees,
  zoomAtPoint,
} from "./geometry";

export type LoupeShape = "circle" | "square";

export const MIN_LOUPE_ZOOM = 1.5;
export const MAX_LOUPE_ZOOM = 12;
export const MIN_LOUPE_SIZE = 120;
export const MAX_LOUPE_SIZE = 440;

const PREFS_KEY = "flecten.image-viewer.loupe.v1";

interface LoupePrefs {
  zoom: number;
  size: number;
  shape: LoupeShape;
}

function readLoupePrefs(): LoupePrefs {
  const fallback: LoupePrefs = { zoom: 3, size: 224, shape: "circle" };
  try {
    const raw = globalThis.localStorage?.getItem(PREFS_KEY);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Partial<LoupePrefs>;
    return {
      zoom:
        typeof parsed.zoom === "number" && Number.isFinite(parsed.zoom)
          ? clamp(parsed.zoom, MIN_LOUPE_ZOOM, MAX_LOUPE_ZOOM)
          : fallback.zoom,
      size:
        typeof parsed.size === "number" && Number.isFinite(parsed.size)
          ? clamp(Math.round(parsed.size), MIN_LOUPE_SIZE, MAX_LOUPE_SIZE)
          : fallback.size,
      shape: parsed.shape === "square" ? "square" : "circle",
    };
  } catch {
    return fallback;
  }
}

function writeLoupePrefs(prefs: LoupePrefs): void {
  try {
    globalThis.localStorage?.setItem(PREFS_KEY, JSON.stringify(prefs));
  } catch {
    // Preference storage is optional; viewer works cleanly without it.
  }
}

export class ImageViewerState {
  zoom = $state(1);
  pan = $state<Point>({ x: 0, y: 0 });
  rotation = $state<RotationDegrees>(0);
  flipX = $state(false);
  flipY = $state(false);
  smooth = $state(false);
  checkerboard = $state(false);
  crispPixels = $state(false);

  loupeHeld = $state(false);
  loupeLocked = $state(false);
  loupeZoom = $state(3);
  loupeSize = $state(224);
  loupeShape = $state<LoupeShape>("circle");
  loupeCursor = $state<Point | null>(null);
  loupeResizing = $state(false);
  interacted = $state(false);

  #resizeTimer: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    const saved = readLoupePrefs();
    this.loupeZoom = saved.zoom;
    this.loupeSize = saved.size;
    this.loupeShape = saved.shape;
  }

  get loupeActive(): boolean {
    return (this.loupeHeld || this.loupeLocked) && this.loupeCursor !== null;
  }

  get isTransformed(): boolean {
    return (
      Math.abs(this.zoom - 1) > 0.01 ||
      Math.abs(this.pan.x) > 1 ||
      Math.abs(this.pan.y) > 1 ||
      this.rotation !== 0 ||
      this.flipX ||
      this.flipY
    );
  }

  resetView(animated = true): void {
    this.smooth = animated;
    this.zoom = 1;
    this.pan = { x: 0, y: 0 };
    this.rotation = 0;
    this.flipX = false;
    this.flipY = false;
  }

  resetZoom(animated = true): void {
    this.smooth = animated;
    this.zoom = 1;
    this.pan = { x: 0, y: 0 };
  }

  setZoomAt(
    nextZoom: number,
    cursorX: number,
    cursorY: number,
    stage: Rect,
    layout: FitLayout,
    animated = false,
  ): void {
    this.interacted = true;
    this.smooth = animated;
    const clampedTarget = clamp(nextZoom, MIN_ZOOM, MAX_ZOOM);
    if (Math.abs(clampedTarget - 1) < 0.025 && Math.abs(this.zoom - 1) > 0.025) {
      this.zoom = 1;
      this.pan = { x: 0, y: 0 };
      return;
    }
    const result = zoomAtPoint(this.zoom, this.pan, clampedTarget, cursorX, cursorY, stage);
    this.zoom = result.zoom;
    this.pan = clampPan(
      result.pan,
      layout.displayWidth,
      layout.displayHeight,
      result.zoom,
      stage.width,
      stage.height,
    );
  }

  setZoomCentered(nextZoom: number, stage: Rect, layout: FitLayout, animated = true): void {
    this.setZoomAt(
      nextZoom,
      stage.left + stage.width / 2,
      stage.top + stage.height / 2,
      stage,
      layout,
      animated,
    );
  }

  setActualSize(stage: Rect, layout: FitLayout): void {
    const target = clamp(layout.actualZoom, MIN_ZOOM, MAX_ZOOM);
    if (Math.abs(this.zoom - target) < 0.03) {
      this.resetZoom(true);
    } else {
      this.setZoomCentered(target, stage, layout, true);
    }
  }

  rotate(delta: 90 | -90): void {
    this.interacted = true;
    this.smooth = true;
    this.rotation = ((((this.rotation + delta) % 360) + 360) % 360) as RotationDegrees;
    this.pan = { x: 0, y: 0 };
  }

  toggleFlipX(): void {
    this.interacted = true;
    this.smooth = true;
    this.flipX = !this.flipX;
  }

  toggleFlipY(): void {
    this.interacted = true;
    this.smooth = true;
    this.flipY = !this.flipY;
  }

  toggleLoupeLock(): void {
    this.interacted = true;
    this.loupeLocked = !this.loupeLocked;
    if (!this.loupeLocked) this.loupeHeld = false;
  }

  stepLoupeZoom(factor: number): void {
    this.interacted = true;
    const next = clamp(
      Math.round(this.loupeZoom * factor * 20) / 20,
      MIN_LOUPE_ZOOM,
      MAX_LOUPE_ZOOM,
    );
    this.loupeZoom = next;
    this.#savePrefs();
  }

  stepLoupeSize(deltaPx: number): void {
    this.interacted = true;
    this.loupeSize = clamp(Math.round(this.loupeSize + deltaPx), MIN_LOUPE_SIZE, MAX_LOUPE_SIZE);
    this.loupeResizing = true;
    clearTimeout(this.#resizeTimer);
    this.#resizeTimer = setTimeout(() => {
      this.loupeResizing = false;
    }, 900);
    this.#savePrefs();
  }

  toggleLoupeShape(): void {
    this.interacted = true;
    this.loupeShape = this.loupeShape === "circle" ? "square" : "circle";
    this.#savePrefs();
  }

  dispose(): void {
    clearTimeout(this.#resizeTimer);
  }

  #savePrefs(): void {
    writeLoupePrefs({
      zoom: this.loupeZoom,
      size: this.loupeSize,
      shape: this.loupeShape,
    });
  }
}
