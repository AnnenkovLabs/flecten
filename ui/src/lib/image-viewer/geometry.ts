export type RotationDegrees = 0 | 90 | 180 | 270;

export interface Point {
  x: number;
  y: number;
}

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface FitLayout {
  /** Base unrotated CSS dimensions rendered on the stage at zoom = 1. */
  baseWidth: number;
  baseHeight: number;
  /** Visual bounding dimensions after rotation at zoom = 1. */
  displayWidth: number;
  displayHeight: number;
  /** Ratio from natural image pixels to CSS pixels at zoom = 1 (Fit). */
  fitScale: number;
  /** Zoom multiplier that renders the image at 1:1 native pixels. */
  actualZoom: number;
}

export interface MinimapRect {
  overflows: boolean;
  /** Normalized [0..1] viewport rectangle over the rotated image bounds. */
  x: number;
  y: number;
  w: number;
  h: number;
}

export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 12;

export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function rotatedSize(
  naturalWidth: number,
  naturalHeight: number,
  rotation: RotationDegrees,
): { width: number; height: number } {
  return rotation === 90 || rotation === 270
    ? { width: naturalHeight, height: naturalWidth }
    : { width: naturalWidth, height: naturalHeight };
}

/** Computes fitted CSS dimensions inside the stage without upscaling tiny images. */
export function fitLayout(
  naturalWidth: number,
  naturalHeight: number,
  stageWidth: number,
  stageHeight: number,
  rotation: RotationDegrees,
  padding = 48,
): FitLayout {
  if (naturalWidth <= 0 || naturalHeight <= 0 || stageWidth <= 0 || stageHeight <= 0) {
    return {
      baseWidth: 0,
      baseHeight: 0,
      displayWidth: 0,
      displayHeight: 0,
      fitScale: 1,
      actualZoom: 1,
    };
  }
  const rot = rotatedSize(naturalWidth, naturalHeight, rotation);
  const availW = Math.max(64, stageWidth - padding * 2);
  const availH = Math.max(64, stageHeight - padding * 2);
  const fitScale = Math.min(1, availW / rot.width, availH / rot.height);
  return {
    baseWidth: naturalWidth * fitScale,
    baseHeight: naturalHeight * fitScale,
    displayWidth: rot.width * fitScale,
    displayHeight: rot.height * fitScale,
    fitScale,
    actualZoom: fitScale > 0 ? 1 / fitScale : 1,
  };
}

/** Zooms around the cursor point so the pixel under the pointer stays stationary. */
export function zoomAtPoint(
  currentZoom: number,
  currentPan: Point,
  targetZoom: number,
  cursorX: number,
  cursorY: number,
  stage: Rect,
): { zoom: number; pan: Point } {
  const nextZoom = clamp(targetZoom, MIN_ZOOM, MAX_ZOOM);
  if (currentZoom <= 0) return { zoom: nextZoom, pan: { x: 0, y: 0 } };
  const dx = cursorX - (stage.left + stage.width / 2);
  const dy = cursorY - (stage.top + stage.height / 2);
  const ratio = nextZoom / currentZoom;
  return {
    zoom: nextZoom,
    pan: {
      x: dx - (dx - currentPan.x) * ratio,
      y: dy - (dy - currentPan.y) * ratio,
    },
  };
}

/** Keeps a zoomed image freely pannable across the canvas without losing it off-screen. */
export function clampPan(
  pan: Point,
  displayWidth: number,
  displayHeight: number,
  zoom: number,
  stageWidth: number,
  stageHeight: number,
): Point {
  if (zoom <= 1) return { x: 0, y: 0 };
  const scaledW = displayWidth * zoom;
  const scaledH = displayHeight * zoom;
  const slack = 48;
  const maxX = Math.abs(scaledW - stageWidth) / 2 + slack;
  const maxY = Math.abs(scaledH - stageHeight) / 2 + slack;
  return {
    x: clamp(pan.x, -maxX, maxX),
    y: clamp(pan.y, -maxY, maxY),
  };
}

/** Maps a viewport pointer coordinate into normalized [0..1] unrotated image coordinates. */
export function stagePointToNormalizedImage(
  clientX: number,
  clientY: number,
  stage: Rect,
  layout: FitLayout,
  zoom: number,
  pan: Point,
  rotation: RotationDegrees,
  flipX: boolean,
  flipY: boolean,
): Point | null {
  if (layout.baseWidth <= 0 || layout.baseHeight <= 0 || zoom <= 0) return null;
  const sx = clientX - (stage.left + stage.width / 2);
  const sy = clientY - (stage.top + stage.height / 2);
  const rx = (sx - pan.x) / zoom;
  const ry = (sy - pan.y) / zoom;
  let fx = rx;
  let fy = ry;
  if (rotation === 90) {
    fx = ry;
    fy = -rx;
  } else if (rotation === 180) {
    fx = -rx;
    fy = -ry;
  } else if (rotation === 270) {
    fx = -ry;
    fy = rx;
  }
  const ix = flipX ? -fx : fx;
  const iy = flipY ? -fy : fy;
  return {
    x: ix / layout.baseWidth + 0.5,
    y: iy / layout.baseHeight + 0.5,
  };
}

/** Checks whether a normalized image coordinate lies inside [0..1, 0..1]. */
export function isInsideImage(point: Point | null): point is Point {
  return point !== null && point.x >= 0 && point.x <= 1 && point.y >= 0 && point.y <= 1;
}

/** Computes the normalized viewport box for the corner minimap when the zoomed image overflows. */
export function minimapViewport(
  displayWidth: number,
  displayHeight: number,
  zoom: number,
  pan: Point,
  stageWidth: number,
  stageHeight: number,
): MinimapRect {
  const scaledW = displayWidth * zoom;
  const scaledH = displayHeight * zoom;
  if (scaledW <= stageWidth + 4 && scaledH <= stageHeight + 4) {
    return { overflows: false, x: 0, y: 0, w: 1, h: 1 };
  }
  const visibleW = Math.min(1, stageWidth / scaledW);
  const visibleH = Math.min(1, stageHeight / scaledH);
  const centerX = 0.5 - pan.x / scaledW;
  const centerY = 0.5 - pan.y / scaledH;
  return {
    overflows: true,
    x: clamp(centerX - visibleW / 2, 0, 1 - visibleW),
    y: clamp(centerY - visibleH / 2, 0, 1 - visibleH),
    w: visibleW,
    h: visibleH,
  };
}

/** Converts a normalized click/drag point on the minimap back into stage pan coordinates. */
export function panFromMinimapPoint(
  normX: number,
  normY: number,
  displayWidth: number,
  displayHeight: number,
  zoom: number,
  stageWidth: number,
  stageHeight: number,
): Point {
  const scaledW = displayWidth * zoom;
  const scaledH = displayHeight * zoom;
  const raw = {
    x: (0.5 - clamp(normX, 0, 1)) * scaledW,
    y: (0.5 - clamp(normY, 0, 1)) * scaledH,
  };
  return clampPan(raw, displayWidth, displayHeight, zoom, stageWidth, stageHeight);
}
