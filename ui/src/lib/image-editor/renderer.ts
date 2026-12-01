import { arrowHeadPoints, rotatedDimensions } from "./geometry";
import type {
  Annotation,
  BlurLevel,
  CropRect,
  EditorTool,
  Point,
  RotationDegrees,
  ShapeAnnotation,
  StrokeAnnotation,
  TextAnnotation,
} from "./types";

function unitScale(width: number, height: number): number {
  return Math.min(width, height) / 1000;
}

function blurBlockSize(level: BlurLevel | undefined, w: number, h: number): number {
  const base = Math.min(w, h);
  if (level === "fine") return Math.max(4, Math.round(base * 0.008));
  if (level === "strong") return Math.max(24, Math.round(base * 0.05));
  return Math.max(12, Math.round(base * 0.022));
}

function drawBaseImage(
  ctx: CanvasRenderingContext2D,
  image: HTMLImageElement,
  rotation: RotationDegrees,
  crop: CropRect,
  destW: number,
  destH: number,
): void {
  const rot = rotatedDimensions(image.naturalWidth, image.naturalHeight, rotation);
  const full = document.createElement("canvas");
  full.width = rot.width;
  full.height = rot.height;
  const fctx = full.getContext("2d");
  if (fctx) {
    fctx.save();
    fctx.translate(rot.width / 2, rot.height / 2);
    fctx.rotate((rotation * Math.PI) / 180);
    fctx.drawImage(image, -image.naturalWidth / 2, -image.naturalHeight / 2);
    fctx.restore();
  }
  const sx = crop.x * rot.width;
  const sy = crop.y * rot.height;
  const sw = Math.max(1, crop.w * rot.width);
  const sh = Math.max(1, crop.h * rot.height);
  ctx.drawImage(full, sx, sy, sw, sh, 0, 0, destW, destH);
}

function drawStroke(
  ctx: CanvasRenderingContext2D,
  item: StrokeAnnotation,
  w: number,
  h: number,
): void {
  if (item.points.length === 0) return;
  const scale = unitScale(w, h);
  const isHighlighter = item.kind === "highlighter";
  ctx.save();
  ctx.strokeStyle = item.color;
  ctx.fillStyle = item.color;
  ctx.lineWidth = Math.max(2, item.width * scale * (isHighlighter ? 2.6 : 1));
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.globalAlpha = isHighlighter ? 0.38 : 1;

  const first = item.points[0];
  if (!first) {
    ctx.restore();
    return;
  }
  if (item.points.length === 1) {
    ctx.beginPath();
    ctx.arc(first.x * w, first.y * h, ctx.lineWidth / 2, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
    return;
  }

  ctx.beginPath();
  ctx.moveTo(first.x * w, first.y * h);
  for (let i = 1; i < item.points.length - 1; i++) {
    const curr = item.points[i];
    const next = item.points[i + 1];
    if (!curr || !next) continue;
    ctx.quadraticCurveTo(
      curr.x * w,
      curr.y * h,
      ((curr.x + next.x) / 2) * w,
      ((curr.y + next.y) / 2) * h,
    );
  }
  const last = item.points[item.points.length - 1];
  if (last) ctx.lineTo(last.x * w, last.y * h);
  ctx.stroke();
  ctx.restore();
}

function drawBlurGuide(
  ctx: CanvasRenderingContext2D,
  rx: number,
  ry: number,
  rw: number,
  rh: number,
  active: boolean,
): void {
  ctx.save();
  ctx.setLineDash(active ? [7, 5] : [5, 5]);
  ctx.lineWidth = active ? 2 : 1.5;
  ctx.strokeStyle = active ? "rgba(0, 0, 0, 0.72)" : "rgba(0, 0, 0, 0.45)";
  ctx.strokeRect(rx, ry, rw, rh);
  ctx.lineDashOffset = active ? 6 : 5;
  ctx.strokeStyle = active ? "#b7a1e8" : "rgba(255, 255, 255, 0.75)";
  ctx.strokeRect(rx, ry, rw, rh);
  ctx.setLineDash([]);

  if (active) {
    const arm = Math.min(14, rw / 3, rh / 3);
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 2.5;
    ctx.lineCap = "round";
    const corners: [number, number, number, number][] = [
      [rx, ry, 1, 1],
      [rx + rw, ry, -1, 1],
      [rx, ry + rh, 1, -1],
      [rx + rw, ry + rh, -1, -1],
    ];
    for (const [cx, cy, dx, dy] of corners) {
      ctx.beginPath();
      ctx.moveTo(cx + dx * arm, cy);
      ctx.lineTo(cx, cy);
      ctx.lineTo(cx, cy + dy * arm);
      ctx.stroke();
    }
  }
  ctx.restore();
}

function drawShape(
  ctx: CanvasRenderingContext2D,
  item: ShapeAnnotation,
  w: number,
  h: number,
  sourceCanvas: HTMLCanvasElement,
  guide: "none" | "subtle" | "active",
): void {
  const scale = unitScale(w, h);
  const lineWidth = Math.max(2, item.width * scale);
  const x1 = item.from.x * w;
  const y1 = item.from.y * h;
  const x2 = item.to.x * w;
  const y2 = item.to.y * h;

  ctx.save();
  if (item.kind === "blur") {
    const rx = Math.min(x1, x2);
    const ry = Math.min(y1, y2);
    const rw = Math.max(2, Math.abs(x2 - x1));
    const rh = Math.max(2, Math.abs(y2 - y1));
    const block = blurBlockSize(item.blurLevel, w, h);
    const tiny = document.createElement("canvas");
    tiny.width = Math.max(1, Math.round(rw / block));
    tiny.height = Math.max(1, Math.round(rh / block));
    const tctx = tiny.getContext("2d");
    if (tctx) {
      tctx.imageSmoothingEnabled = true;
      tctx.drawImage(sourceCanvas, rx, ry, rw, rh, 0, 0, tiny.width, tiny.height);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(tiny, 0, 0, tiny.width, tiny.height, rx, ry, rw, rh);
    }
    if (guide !== "none") drawBlurGuide(ctx, rx, ry, rw, rh, guide === "active");
    ctx.restore();
    return;
  }

  ctx.strokeStyle = item.color;
  ctx.fillStyle = item.color;
  ctx.lineWidth = lineWidth;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  if (item.kind === "arrow") {
    const headLen = Math.max(14 * scale, lineWidth * 3.2);
    const head = arrowHeadPoints({ x: x1, y: y1 }, { x: x2, y: y2 }, headLen);
    const angle = Math.atan2(y2 - y1, x2 - x1);
    const shaftEndX = head ? x2 - Math.cos(angle) * (headLen * 0.68) : x2;
    const shaftEndY = head ? y2 - Math.sin(angle) * (headLen * 0.68) : y2;

    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(shaftEndX, shaftEndY);
    ctx.stroke();

    if (head) {
      ctx.beginPath();
      ctx.moveTo(head[0].x, head[0].y);
      ctx.lineTo(head[1].x, head[1].y);
      ctx.lineTo(head[2].x, head[2].y);
      ctx.closePath();
      ctx.fill();
    }
  } else if (item.kind === "rect") {
    const rx = Math.min(x1, x2);
    const ry = Math.min(y1, y2);
    const rw = Math.abs(x2 - x1);
    const rh = Math.abs(y2 - y1);
    const radius = Math.min(12 * scale, rw / 4, rh / 4);
    ctx.beginPath();
    ctx.roundRect(rx, ry, rw, rh, radius);
    ctx.stroke();
  } else if (item.kind === "ellipse") {
    const cx = (x1 + x2) / 2;
    const cy = (y1 + y2) / 2;
    const rx = Math.abs(x2 - x1) / 2;
    const ry = Math.abs(y2 - y1) / 2;
    if (rx > 0.5 && ry > 0.5) {
      ctx.beginPath();
      ctx.ellipse(cx, cy, rx, ry, 0, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
  ctx.restore();
}

function drawText(ctx: CanvasRenderingContext2D, item: TextAnnotation, w: number, h: number): void {
  if (!item.text.trim()) return;
  const scale = unitScale(w, h);
  const fontSize = Math.max(14, Math.round(item.size * scale * 2.2));
  const lineHeight = Math.round(fontSize * 1.25);
  const lines = item.text.split("\n");
  const x = item.position.x * w;
  const y = item.position.y * h;

  ctx.save();
  ctx.font = `700 ${fontSize}px "Manrope", system-ui, -apple-system, sans-serif`;
  ctx.textBaseline = "top";
  ctx.textAlign = "left";

  if (item.style === "badge") {
    const padX = Math.round(fontSize * 0.42);
    const padY = Math.round(fontSize * 0.24);
    const maxW = Math.max(...lines.map((line) => ctx.measureText(line).width));
    ctx.fillStyle = item.color;
    ctx.beginPath();
    ctx.roundRect(
      x - padX,
      y - padY,
      maxW + padX * 2,
      lines.length * lineHeight + padY * 2,
      Math.round(fontSize * 0.3),
    );
    ctx.fill();
    const darkText =
      item.color === "#ffffff" || item.color === "#ffd60a" || item.color === "#64d2ff";
    ctx.fillStyle = darkText ? "#171717" : "#ffffff";
    for (let idx = 0; idx < lines.length; idx++) {
      ctx.fillText(lines[idx] ?? "", x, y + idx * lineHeight);
    }
  } else {
    ctx.lineJoin = "round";
    ctx.lineWidth = Math.max(3, fontSize * 0.14);
    ctx.strokeStyle = item.color === "#171717" ? "rgba(255,255,255,0.85)" : "rgba(0,0,0,0.72)";
    ctx.fillStyle = item.color;
    lines.forEach((line, idx) => {
      const ly = y + idx * lineHeight;
      ctx.strokeText(line, x, ly);
      ctx.fillText(line, x, ly);
    });
  }
  ctx.restore();
}

function drawCropOverlay(
  ctx: CanvasRenderingContext2D,
  crop: CropRect,
  w: number,
  h: number,
): void {
  const x = crop.x * w;
  const y = crop.y * h;
  const cw = crop.w * w;
  const ch = crop.h * h;

  ctx.save();
  ctx.fillStyle = "rgba(0, 0, 0, 0.56)";
  ctx.beginPath();
  ctx.rect(0, 0, w, h);
  ctx.rect(x, y, cw, ch);
  ctx.fill("evenodd");

  ctx.strokeStyle = "rgba(255, 255, 255, 0.92)";
  ctx.lineWidth = 2;
  ctx.strokeRect(x, y, cw, ch);

  ctx.strokeStyle = "rgba(255, 255, 255, 0.28)";
  ctx.lineWidth = 1;
  for (const frac of [1 / 3, 2 / 3]) {
    ctx.beginPath();
    ctx.moveTo(x + cw * frac, y);
    ctx.lineTo(x + cw * frac, y + ch);
    ctx.moveTo(x, y + ch * frac);
    ctx.lineTo(x + cw, y + ch * frac);
    ctx.stroke();
  }

  const arm = Math.min(22, cw / 4, ch / 4);
  ctx.strokeStyle = "#b7a1e8";
  ctx.lineWidth = 4;
  ctx.lineCap = "round";
  const corners: [number, number, number, number][] = [
    [x, y, 1, 1],
    [x + cw, y, -1, 1],
    [x, y + ch, 1, -1],
    [x + cw, y + ch, -1, -1],
  ];
  for (const [cx, cy, dx, dy] of corners) {
    ctx.beginPath();
    ctx.moveTo(cx + dx * arm, cy);
    ctx.lineTo(cx, cy);
    ctx.lineTo(cx, cy + dy * arm);
    ctx.stroke();
  }
  ctx.restore();
}

function drawCursorRing(
  ctx: CanvasRenderingContext2D,
  cursor: Point,
  tool: EditorTool,
  color: string,
  strokeSize: number,
  w: number,
  h: number,
): void {
  if (tool !== "brush" && tool !== "highlighter" && tool !== "eraser") return;
  const scale = unitScale(w, h);
  const radius =
    tool === "eraser"
      ? Math.max(10, Math.min(w, h) * 0.024)
      : Math.max(3, (strokeSize * scale * (tool === "highlighter" ? 2.6 : 1)) / 2);
  ctx.save();
  ctx.beginPath();
  ctx.arc(cursor.x * w, cursor.y * h, radius, 0, Math.PI * 2);
  if (tool === "eraser") {
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 2;
    ctx.stroke();
  } else {
    ctx.fillStyle = color;
    ctx.globalAlpha = tool === "highlighter" ? 0.3 : 0.25;
    ctx.fill();
    ctx.globalAlpha = 0.9;
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }
  ctx.restore();
}

export function renderComposition(
  canvas: HTMLCanvasElement,
  image: HTMLImageElement,
  options: {
    rotation: RotationDegrees;
    crop: CropRect;
    annotations: readonly Annotation[];
    draftAnnotation?: Annotation | null | undefined;
    pendingCrop?: CropRect | null | undefined;
    showBlurGuides?: boolean | undefined;
    cursor?:
      | { point: Point; tool: EditorTool; color: string; strokeSize: number }
      | null
      | undefined;
  },
): void {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  drawBaseImage(ctx, image, options.rotation, options.crop, w, h);

  let baseSnapshot: HTMLCanvasElement | null = null;
  const ensureSnapshot = (): HTMLCanvasElement => {
    if (!baseSnapshot) {
      baseSnapshot = document.createElement("canvas");
      baseSnapshot.width = w;
      baseSnapshot.height = h;
      baseSnapshot.getContext("2d")?.drawImage(canvas, 0, 0);
    }
    return baseSnapshot;
  };

  const renderItem = (item: Annotation, isDraft: boolean): void => {
    switch (item.kind) {
      case "brush":
      case "highlighter":
        drawStroke(ctx, item, w, h);
        break;
      case "text":
        drawText(ctx, item, w, h);
        break;
      case "arrow":
      case "rect":
      case "ellipse":
      case "blur": {
        const guide =
          item.kind !== "blur"
            ? "none"
            : isDraft
              ? "active"
              : options.showBlurGuides
                ? "subtle"
                : "none";
        drawShape(ctx, item, w, h, item.kind === "blur" ? ensureSnapshot() : canvas, guide);
        break;
      }
    }
  };

  for (const item of options.annotations) renderItem(item, false);
  if (options.draftAnnotation) renderItem(options.draftAnnotation, true);
  if (options.pendingCrop) drawCropOverlay(ctx, options.pendingCrop, w, h);
  if (options.cursor && !options.pendingCrop) {
    drawCursorRing(
      ctx,
      options.cursor.point,
      options.cursor.tool,
      options.cursor.color,
      options.cursor.strokeSize,
      w,
      h,
    );
  }
}

/** Exports the edited composition at full native resolution as a PNG data URL. */
export function exportEditedImage(
  image: HTMLImageElement,
  rotation: RotationDegrees,
  crop: CropRect,
  annotations: readonly Annotation[],
): string {
  const rot = rotatedDimensions(image.naturalWidth, image.naturalHeight, rotation);
  const out = document.createElement("canvas");
  out.width = Math.max(1, Math.round(rot.width * crop.w));
  out.height = Math.max(1, Math.round(rot.height * crop.h));
  renderComposition(out, image, { rotation, crop, annotations });
  return out.toDataURL("image/png");
}
