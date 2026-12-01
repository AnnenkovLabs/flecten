export type EditorMode = "view" | "edit";

export type EditorTool =
  | "brush"
  | "arrow"
  | "highlighter"
  | "rect"
  | "ellipse"
  | "text"
  | "blur"
  | "eraser";

export type TextStyle = "outline" | "badge";

export type BlurLevel = "fine" | "medium" | "strong";

export type RotationDegrees = 0 | 90 | 180 | 270;

export type CropHandle = "move" | "nw" | "ne" | "sw" | "se" | "new";

export interface Point {
  x: number;
  y: number;
}

export interface CropRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface StrokeAnnotation {
  id: string;
  kind: "brush" | "highlighter";
  color: string;
  width: number;
  points: Point[];
}

export interface ShapeAnnotation {
  id: string;
  kind: "arrow" | "rect" | "ellipse" | "blur";
  color: string;
  width: number;
  from: Point;
  to: Point;
  blurLevel?: BlurLevel | undefined;
}

export interface TextAnnotation {
  id: string;
  kind: "text";
  color: string;
  size: number;
  style: TextStyle;
  position: Point;
  text: string;
}

export type Annotation = StrokeAnnotation | ShapeAnnotation | TextAnnotation;

export interface EditorSnapshot {
  annotations: Annotation[];
  rotation: RotationDegrees;
  crop: CropRect;
}

export interface ImageTarget {
  path?: string | undefined;
  previewUrl?: string | undefined;
  attachmentId?: string | undefined;
  label: string;
  name: string;
}

export const FULL_CROP: CropRect = { x: 0, y: 0, w: 1, h: 1 };

export const PALETTE_COLORS = [
  "#ff453a",
  "#ff9f0a",
  "#ffd60a",
  "#30d158",
  "#64d2ff",
  "#0a84ff",
  "#b7a1e8",
  "#ff375f",
  "#ffffff",
  "#171717",
] as const;

export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 5;
export const MIN_STROKE_SIZE = 2;
export const MAX_STROKE_SIZE = 24;
