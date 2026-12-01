import {
  clamp,
  composeCrop,
  constrainShapePoint,
  hitTestAnnotation,
  isFullCrop,
  nextRotation,
  remapAnnotationsForCrop,
  rotateAnnotationsCw,
  rotateCropCw,
} from "./geometry";
import {
  type Annotation,
  type BlurLevel,
  type CropRect,
  type EditorMode,
  type EditorSnapshot,
  type EditorTool,
  FULL_CROP,
  MAX_STROKE_SIZE,
  MAX_ZOOM,
  MIN_STROKE_SIZE,
  MIN_ZOOM,
  PALETTE_COLORS,
  type Point,
  type RotationDegrees,
  type TextStyle,
} from "./types";

function cloneAnnotation(item: Annotation): Annotation {
  switch (item.kind) {
    case "brush":
    case "highlighter":
      return { ...item, points: item.points.map((pt) => ({ ...pt })) };
    case "text":
      return { ...item, position: { ...item.position } };
    case "arrow":
    case "rect":
    case "ellipse":
    case "blur":
      return { ...item, from: { ...item.from }, to: { ...item.to } };
  }
}

function cloneSnapshot(snapshot: EditorSnapshot): EditorSnapshot {
  return {
    annotations: snapshot.annotations.map(cloneAnnotation),
    rotation: snapshot.rotation,
    crop: { ...snapshot.crop },
  };
}

export class ImageEditorState {
  mode = $state<EditorMode>("view");
  tool = $state<EditorTool>("brush");
  color = $state<string>(PALETTE_COLORS[0]);
  strokeSize = $state<number>(7);
  textStyle = $state<TextStyle>("outline");
  blurLevel = $state<BlurLevel>("medium");

  annotations = $state<Annotation[]>([]);
  draft = $state<Annotation | null>(null);
  hoverPoint = $state<Point | null>(null);
  rotation = $state<RotationDegrees>(0);
  crop = $state<CropRect>({ ...FULL_CROP });

  cropping = $state(false);
  pendingCrop = $state<CropRect>({ x: 0.08, y: 0.08, w: 0.84, h: 0.84 });

  zoom = $state(1);
  pan = $state<Point>({ x: 0, y: 0 });

  undoStack = $state<EditorSnapshot[]>([]);
  redoStack = $state<EditorSnapshot[]>([]);

  textDraft = $state<{ position: Point; value: string; editingId?: string } | null>(null);

  get canUndo(): boolean {
    return this.undoStack.length > 0;
  }

  get canRedo(): boolean {
    return this.redoStack.length > 0;
  }

  get dirty(): boolean {
    return this.annotations.length > 0 || this.rotation !== 0 || !isFullCrop(this.crop);
  }

  snapshot(): EditorSnapshot {
    return cloneSnapshot({
      annotations: this.annotations,
      rotation: this.rotation,
      crop: this.crop,
    });
  }

  #pushUndo(): void {
    this.undoStack = [...this.undoStack.slice(-49), this.snapshot()];
    this.redoStack = [];
  }

  enterEdit(): void {
    this.mode = "edit";
    this.zoom = 1;
    this.pan = { x: 0, y: 0 };
  }

  exitEdit(): void {
    this.cropping = false;
    this.draft = null;
    this.textDraft = null;
    this.hoverPoint = null;
    this.mode = "view";
  }

  selectTool(tool: EditorTool): void {
    this.commitTextDraft();
    this.cropping = false;
    this.tool = tool;
  }

  setStrokeSize(size: number): void {
    this.strokeSize = clamp(Math.round(size), MIN_STROKE_SIZE, MAX_STROKE_SIZE);
  }

  toggleTextStyle(): void {
    this.textStyle = this.textStyle === "outline" ? "badge" : "outline";
  }

  setBlurLevel(level: BlurLevel): void {
    this.blurLevel = level;
    const last = this.annotations[this.annotations.length - 1];
    if (last && last.kind === "blur" && last.blurLevel !== level) {
      this.#pushUndo();
      this.annotations = [...this.annotations.slice(0, -1), { ...last, blurLevel: level }];
    }
  }

  setZoom(next: number): void {
    this.zoom = clamp(Number(next.toFixed(2)), MIN_ZOOM, MAX_ZOOM);
    if (this.zoom <= 1) this.pan = { x: 0, y: 0 };
  }

  resetZoom(): void {
    this.zoom = 1;
    this.pan = { x: 0, y: 0 };
  }

  beginDraw(point: Point): void {
    if (this.cropping) return;
    if (this.tool === "text") {
      this.commitTextDraft();
      const existing = [...this.annotations]
        .reverse()
        .find((item) => item.kind === "text" && hitTestAnnotation(item, point));
      if (existing && existing.kind === "text") {
        this.color = existing.color;
        this.textStyle = existing.style;
        this.textDraft = {
          position: { ...existing.position },
          value: existing.text,
          editingId: existing.id,
        };
      } else {
        this.textDraft = { position: point, value: "" };
      }
      return;
    }
    if (this.tool === "eraser") {
      this.eraseAt(point);
      return;
    }
    const id = crypto.randomUUID();
    if (this.tool === "brush" || this.tool === "highlighter") {
      this.draft = {
        id,
        kind: this.tool,
        color: this.color,
        width: this.strokeSize,
        points: [point],
      };
      return;
    }
    this.draft = {
      id,
      kind: this.tool,
      color: this.color,
      width: this.strokeSize,
      from: point,
      to: point,
      ...(this.tool === "blur" ? { blurLevel: this.blurLevel } : {}),
    };
  }

  continueDraw(point: Point, shiftKey = false): void {
    if (this.tool === "eraser") {
      this.eraseAt(point);
      return;
    }
    const current = this.draft;
    if (!current) return;
    switch (current.kind) {
      case "brush":
      case "highlighter": {
        const prev = current.points[current.points.length - 1];
        if (prev && Math.hypot(point.x - prev.x, point.y - prev.y) < 0.002) return;
        this.draft = { ...current, points: [...current.points, point] };
        break;
      }
      case "arrow":
      case "rect":
      case "ellipse":
      case "blur": {
        const to = shiftKey ? constrainShapePoint(current.kind, current.from, point) : point;
        this.draft = { ...current, to };
        break;
      }
      case "text":
        break;
    }
  }

  endDraw(): void {
    const current = this.draft;
    if (!current) return;
    this.draft = null;
    if (
      current.kind === "arrow" ||
      current.kind === "rect" ||
      current.kind === "ellipse" ||
      current.kind === "blur"
    ) {
      if (Math.hypot(current.to.x - current.from.x, current.to.y - current.from.y) < 0.006) return;
    }
    this.#pushUndo();
    this.annotations = [...this.annotations, current];
  }

  eraseAt(point: Point): void {
    const hit = [...this.annotations].reverse().find((item) => hitTestAnnotation(item, point));
    if (!hit) return;
    this.#pushUndo();
    this.annotations = this.annotations.filter((item) => item.id !== hit.id);
  }

  clearAnnotations(): void {
    if (this.annotations.length === 0) return;
    this.commitTextDraft();
    this.#pushUndo();
    this.annotations = [];
  }

  commitTextDraft(): void {
    const draft = this.textDraft;
    if (!draft) return;
    this.textDraft = null;
    const trimmed = draft.value.trim();
    if (draft.editingId) {
      this.#pushUndo();
      if (!trimmed) {
        this.annotations = this.annotations.filter((item) => item.id !== draft.editingId);
      } else {
        this.annotations = this.annotations.map((item) =>
          item.id === draft.editingId && item.kind === "text"
            ? {
                ...item,
                text: trimmed,
                color: this.color,
                size: Math.max(12, this.strokeSize * 2.2),
                style: this.textStyle,
                position: draft.position,
              }
            : item,
        );
      }
      return;
    }
    if (!trimmed) return;
    this.#pushUndo();
    this.annotations = [
      ...this.annotations,
      {
        id: crypto.randomUUID(),
        kind: "text",
        color: this.color,
        size: Math.max(12, this.strokeSize * 2.2),
        style: this.textStyle,
        position: draft.position,
        text: trimmed,
      },
    ];
  }

  rotateClockwise(): void {
    this.commitTextDraft();
    this.cropping = false;
    this.#pushUndo();
    this.rotation = nextRotation(this.rotation);
    this.crop = rotateCropCw(this.crop);
    this.annotations = rotateAnnotationsCw(this.annotations);
  }

  toggleCrop(): void {
    this.commitTextDraft();
    this.cropping = !this.cropping;
    if (this.cropping) {
      this.pendingCrop = { x: 0.08, y: 0.08, w: 0.84, h: 0.84 };
    }
  }

  applyCrop(): void {
    if (!this.cropping) return;
    const inner = this.pendingCrop;
    this.cropping = false;
    if (isFullCrop(inner)) return;
    this.#pushUndo();
    this.crop = composeCrop(this.crop, inner);
    this.annotations = remapAnnotationsForCrop(this.annotations, inner);
  }

  undo(): void {
    this.commitTextDraft();
    const prev = this.undoStack[this.undoStack.length - 1];
    if (!prev) return;
    this.redoStack = [...this.redoStack, this.snapshot()];
    this.undoStack = this.undoStack.slice(0, -1);
    this.annotations = prev.annotations;
    this.rotation = prev.rotation;
    this.crop = prev.crop;
    this.cropping = false;
  }

  redo(): void {
    this.commitTextDraft();
    const next = this.redoStack[this.redoStack.length - 1];
    if (!next) return;
    this.undoStack = [...this.undoStack, this.snapshot()];
    this.redoStack = this.redoStack.slice(0, -1);
    this.annotations = next.annotations;
    this.rotation = next.rotation;
    this.crop = next.crop;
    this.cropping = false;
  }

  resetAll(): void {
    if (!this.dirty) return;
    this.commitTextDraft();
    this.cropping = false;
    this.#pushUndo();
    this.annotations = [];
    this.rotation = 0;
    this.crop = { ...FULL_CROP };
  }
}
