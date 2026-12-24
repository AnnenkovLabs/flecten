export const LIMITS = {
  triangles: 60_000,
  drawCalls: 60,
  /** Texts, code sheets, pictures and lifted lines alive at once. */
  media: 24,
  /** Bytes of geometry in one message. */
  bytes: 2 * 1024 * 1024,
  /** Retained across messages, so lines and points cannot pile up without bound. */
  vertices: 180_000,
  coordinate: 100,
  textChars: 300,
  sayChars: 200,
  /** Sentences per play, and per message. */
  says: 60,
  saysAtOnce: 8,
  codeLines: 14,
  codeLineChars: 200,
  codeChars: 100_000,
  json: 512 * 1024,
};
export type Limits = typeof LIMITS;

/** What the stage may occupy, in metres around the anchor. */
export const VOLUME = { x: 0.55, y: 0.6, z: 0.25 } as const;

/** Size of the WebAssembly.Memory: the only memory limit QuickJS built with Emscripten obeys. */
export const MEMORY_PAGES = 1536; // 96 MB
export const INTERRUPT_MS = 800;
export const WATCHDOG_MS = 1000;
export const BOOT_MS = 10_000;

export type MeshKind = "mesh" | "instanced" | "line" | "segments" | "loop" | "points";
export type MediaKind = "text" | "code" | "picture" | "lift";
export type NodeKind = MeshKind | MediaKind;

export interface TextSpec {
  text: string;
  size: number;
  color: number;
  width: number;
  weight: 600 | 800;
  /** The sentence of a step, not a text the author made. */
  sentence: boolean;
}
export interface CodeSpec {
  lines: string[];
  language: string;
  highlight: number[];
  removed: number[];
  added: number[];
  /** 0 fits the sheet to its longest line. */
  width: number;
}
export interface PictureSpec {
  name: string;
  width: number;
  /** Left, top, width, height as fractions of the picture. */
  crop: [number, number, number, number];
}
export interface LiftSpec {
  of: number;
  line: number;
}
export type MediaSpec = TextSpec | CodeSpec | PictureSpec | LiftSpec;

export interface StepInput {
  selects: number[];
  /** Ids of sentences that have been spoken. */
  said: number[];
  /** Where the stage laid out an object: [id, x, y, z]. */
  home: [number, number, number, number][];
}

export type ToWorker =
  | { type: "run"; code: string; pictures: string[]; time: number }
  | { type: "step"; time: number; input: string };

export type FromWorker =
  | { type: "booted" }
  | { type: "phase"; phase: string }
  | { type: "frame"; ms: number; done: boolean; json: string; buffers: ArrayBuffer[] }
  | { type: "error"; error: string };
