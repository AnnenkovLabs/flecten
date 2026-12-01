import {
  type Annotation,
  type CropHandle,
  type CropRect,
  FULL_CROP,
  type Point,
  type RotationDegrees,
} from "./types";

export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

export function clampPoint(point: Point): Point {
  return { x: clamp(point.x, 0, 1), y: clamp(point.y, 0, 1) };
}

export function nextRotation(current: RotationDegrees): RotationDegrees {
  return ((current + 90) % 360) as RotationDegrees;
}

export function rotatedDimensions(
  width: number,
  height: number,
  rotation: RotationDegrees,
): { width: number; height: number } {
  return rotation === 90 || rotation === 270 ? { width: height, height: width } : { width, height };
}

export function isFullCrop(crop: CropRect): boolean {
  return crop.x <= 0.001 && crop.y <= 0.001 && crop.w >= 0.999 && crop.h >= 0.999;
}

export function normalizeCrop(from: Point, to: Point): CropRect {
  const x1 = clamp(Math.min(from.x, to.x), 0, 1);
  const y1 = clamp(Math.min(from.y, to.y), 0, 1);
  const x2 = clamp(Math.max(from.x, to.x), 0, 1);
  const y2 = clamp(Math.max(from.y, to.y), 0, 1);
  return { x: x1, y: y1, w: Math.max(0.05, x2 - x1), h: Math.max(0.05, y2 - y1) };
}

/** Constrains shape endpoint when Shift is held (45 deg for arrow, 1:1 for rect/ellipse). */
export function constrainShapePoint(
  kind: "arrow" | "rect" | "ellipse" | "blur",
  from: Point,
  to: Point,
): Point {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  if (kind === "arrow") {
    const len = Math.hypot(dx, dy);
    if (len < 1e-6) return to;
    const angle = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4);
    return clampPoint({ x: from.x + Math.cos(angle) * len, y: from.y + Math.sin(angle) * len });
  }
  const side = Math.max(Math.abs(dx), Math.abs(dy));
  return clampPoint({
    x: from.x + Math.sign(dx || 1) * side,
    y: from.y + Math.sign(dy || 1) * side,
  });
}

/** Detects whether a pointer landed on a crop corner handle, inside the crop box, or outside. */
export function hitTestCropHandle(crop: CropRect, point: Point, tolerance = 0.045): CropHandle {
  const corners: Array<[CropHandle, Point]> = [
    ["nw", { x: crop.x, y: crop.y }],
    ["ne", { x: crop.x + crop.w, y: crop.y }],
    ["sw", { x: crop.x, y: crop.y + crop.h }],
    ["se", { x: crop.x + crop.w, y: crop.y + crop.h }],
  ];
  for (const [handle, corner] of corners) {
    if (Math.hypot(point.x - corner.x, point.y - corner.y) <= tolerance) return handle;
  }
  if (
    point.x >= crop.x &&
    point.x <= crop.x + crop.w &&
    point.y >= crop.y &&
    point.y <= crop.y + crop.h
  ) {
    return "move";
  }
  return "new";
}

/** Updates a crop rectangle when dragging a corner handle or moving the selection. */
export function updateCropByHandle(
  initial: CropRect,
  handle: CropHandle,
  origin: Point,
  current: Point,
): CropRect {
  const minSize = 0.05;
  if (handle === "new") return normalizeCrop(origin, current);
  if (handle === "move") {
    const dx = current.x - origin.x;
    const dy = current.y - origin.y;
    return {
      x: clamp(initial.x + dx, 0, 1 - initial.w),
      y: clamp(initial.y + dy, 0, 1 - initial.h),
      w: initial.w,
      h: initial.h,
    };
  }
  let left = initial.x;
  let right = initial.x + initial.w;
  let top = initial.y;
  let bottom = initial.y + initial.h;
  if (handle === "nw" || handle === "sw") left = clamp(current.x, 0, right - minSize);
  if (handle === "ne" || handle === "se") right = clamp(current.x, left + minSize, 1);
  if (handle === "nw" || handle === "ne") top = clamp(current.y, 0, bottom - minSize);
  if (handle === "sw" || handle === "se") bottom = clamp(current.y, top + minSize, 1);
  return { x: left, y: top, w: right - left, h: bottom - top };
}

/** Rotates a normalized point 90 degrees clockwise. */
export function rotatePointCw(point: Point): Point {
  return { x: 1 - point.y, y: point.x };
}

/** Rotates all annotations 90 degrees clockwise so marks stay aligned with the photo. */
export function rotateAnnotationsCw(annotations: readonly Annotation[]): Annotation[] {
  return annotations.map((item): Annotation => {
    switch (item.kind) {
      case "brush":
      case "highlighter":
        return { ...item, points: item.points.map(rotatePointCw) };
      case "text":
        return { ...item, position: rotatePointCw(item.position) };
      default:
        return { ...item, from: rotatePointCw(item.from), to: rotatePointCw(item.to) };
    }
  });
}

/** Composes an interactive crop selection (in current view coordinates) onto the active crop. */
export function composeCrop(base: CropRect, inner: CropRect): CropRect {
  const x = clamp(base.x + inner.x * base.w, 0, 1);
  const y = clamp(base.y + inner.y * base.h, 0, 1);
  const w = clamp(inner.w * base.w, 0.05, 1 - x);
  const h = clamp(inner.h * base.h, 0.05, 1 - y);
  return { x, y, w, h };
}

/** Remaps annotations from the pre-crop frame into the newly cropped frame. */
export function remapAnnotationsForCrop(
  annotations: readonly Annotation[],
  crop: CropRect,
): Annotation[] {
  if (isFullCrop(crop)) return [...annotations];
  const remap = (pt: Point): Point => ({
    x: (pt.x - crop.x) / crop.w,
    y: (pt.y - crop.y) / crop.h,
  });
  const scale = 1 / Math.min(crop.w, crop.h);
  return annotations.map((item): Annotation => {
    switch (item.kind) {
      case "brush":
      case "highlighter":
        return { ...item, width: item.width * scale, points: item.points.map(remap) };
      case "text":
        return { ...item, size: item.size * scale, position: remap(item.position) };
      default:
        return {
          ...item,
          width: item.width * scale,
          from: remap(item.from),
          to: remap(item.to),
        };
    }
  });
}

/** Rotates a crop rect 90 degrees clockwise inside the unrotated coordinate space. */
export function rotateCropCw(crop: CropRect): CropRect {
  if (isFullCrop(crop)) return { ...FULL_CROP };
  return {
    x: clamp(1 - (crop.y + crop.h), 0, 1),
    y: clamp(crop.x, 0, 1),
    w: crop.h,
    h: crop.w,
  };
}

function pointToSegmentDist(p: Point, a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= 1e-9) return Math.hypot(p.x - a.x, p.y - a.y);
  const t = clamp(((p.x - a.x) * dx + (p.y - a.y) * dy) / lenSq, 0, 1);
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

/** Hit-test an annotation in normalized coordinates for eraser and text selection. */
export function hitTestAnnotation(item: Annotation, point: Point, tolerance = 0.025): boolean {
  switch (item.kind) {
    case "brush":
    case "highlighter": {
      const pad = tolerance + (item.kind === "highlighter" ? 0.015 : 0.005);
      if (item.points.length === 1) {
        const p0 = item.points[0];
        return p0 ? Math.hypot(point.x - p0.x, point.y - p0.y) <= pad : false;
      }
      for (let i = 1; i < item.points.length; i++) {
        const a = item.points[i - 1];
        const b = item.points[i];
        if (a && b && pointToSegmentDist(point, a, b) <= pad) return true;
      }
      return false;
    }
    case "arrow":
      return pointToSegmentDist(point, item.from, item.to) <= tolerance + 0.012;
    case "rect":
    case "blur": {
      const minX = Math.min(item.from.x, item.to.x);
      const maxX = Math.max(item.from.x, item.to.x);
      const minY = Math.min(item.from.y, item.to.y);
      const maxY = Math.max(item.from.y, item.to.y);
      if (item.kind === "blur") {
        return point.x >= minX && point.x <= maxX && point.y >= minY && point.y <= maxY;
      }
      const nearLeft =
        Math.abs(point.x - minX) <= tolerance &&
        point.y >= minY - tolerance &&
        point.y <= maxY + tolerance;
      const nearRight =
        Math.abs(point.x - maxX) <= tolerance &&
        point.y >= minY - tolerance &&
        point.y <= maxY + tolerance;
      const nearTop =
        Math.abs(point.y - minY) <= tolerance &&
        point.x >= minX - tolerance &&
        point.x <= maxX + tolerance;
      const nearBottom =
        Math.abs(point.y - maxY) <= tolerance &&
        point.x >= minX - tolerance &&
        point.x <= maxX + tolerance;
      return nearLeft || nearRight || nearTop || nearBottom;
    }
    case "ellipse": {
      const cx = (item.from.x + item.to.x) / 2;
      const cy = (item.from.y + item.to.y) / 2;
      const rx = Math.max(0.005, Math.abs(item.to.x - item.from.x) / 2);
      const ry = Math.max(0.005, Math.abs(item.to.y - item.from.y) / 2);
      const norm = Math.hypot((point.x - cx) / rx, (point.y - cy) / ry);
      const tol = tolerance / Math.min(rx, ry);
      return Math.abs(norm - 1) <= Math.max(0.18, tol);
    }
    case "text": {
      const lines = item.text.split("\n");
      const maxChars = Math.max(1, ...lines.map((line) => line.length));
      const charW = Math.max(0.014, (item.size / 1000) * 0.62);
      const lineH = Math.max(0.032, (item.size / 1000) * 1.35);
      const boxW = maxChars * charW + 0.03;
      const boxH = lines.length * lineH + 0.02;
      return (
        point.x >= item.position.x - 0.015 &&
        point.x <= item.position.x + boxW &&
        point.y >= item.position.y - 0.015 &&
        point.y <= item.position.y + boxH
      );
    }
  }
}

/** Computes triangle vertices for a crisp Telegram-style arrowhead. */
export function arrowHeadPoints(
  from: Point,
  to: Point,
  headLength: number,
): [Point, Point, Point] | null {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const len = Math.hypot(dx, dy);
  if (len < 1) return null;
  const angle = Math.atan2(dy, dx);
  const spread = Math.PI / 6.5;
  return [
    to,
    {
      x: to.x - headLength * Math.cos(angle - spread),
      y: to.y - headLength * Math.sin(angle - spread),
    },
    {
      x: to.x - headLength * Math.cos(angle + spread),
      y: to.y - headLength * Math.sin(angle + spread),
    },
  ];
}
