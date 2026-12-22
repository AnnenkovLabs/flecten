import {
  IMAGE_ASPECT_RATIOS,
  type ImageProgress,
  MAX_IMAGES_PER_CALL,
  type SavedImage,
} from "../../../../shared/image-generation";
import type { RunAction } from "../types";

const ELAPSED_AFTER_MS = 3_000;

export type PicturePhase = "pending" | "done" | "failed" | "cancelled" | "interrupted";

export interface PictureResult {
  model: string;
  pictures: SavedImage[];
}

function record(value: unknown): Record<string, unknown> | undefined {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;
}

function side(value: unknown): number | undefined {
  return typeof value === "number" && value > 0 ? value : undefined;
}

function savedImage(value: unknown): SavedImage[] {
  const entry = record(value);
  if (!entry || typeof entry.path !== "string" || !entry.path) return [];
  const width = side(entry.width);
  const height = side(entry.height);
  return [
    {
      path: entry.path,
      mediaType: typeof entry.mediaType === "string" ? entry.mediaType : "image/png",
      bytes: typeof entry.bytes === "number" ? entry.bytes : 0,
      ...(typeof entry.attachmentId === "string" ? { attachmentId: entry.attachmentId } : {}),
      ...(width && height ? { width, height } : {}),
    },
  ];
}

export function parsePictures(data: unknown): PictureResult | undefined {
  const value = record(data);
  if (value?.kind !== "generated_images" || !Array.isArray(value.images)) return undefined;
  return {
    model: typeof value.model === "string" ? value.model : "",
    pictures: value.images.flatMap(savedImage),
  };
}

/** The service's short message, else the first paragraph of the tool error. */
export function failureMessage(data: unknown, error: string | undefined): string {
  const value = record(data);
  if (value?.kind === "image_error" && typeof value.message === "string" && value.message)
    return value.message;
  return error?.split("\n\n")[0]?.trim() ?? "";
}

/** Width divided by height of the requested shape, square when none was asked. */
export function frameRatio(aspectRatio: unknown): number {
  const known = IMAGE_ASPECT_RATIOS.find((ratio) => ratio === aspectRatio);
  const [width = 1, height = 1] = (known ?? "1:1").split(":").map(Number);
  return width / height;
}

export function frameCount(count: unknown): number {
  return typeof count === "number" && Number.isInteger(count)
    ? Math.min(MAX_IMAGES_PER_CALL, Math.max(1, count))
    : 1;
}

export function picturePhase(action: Pick<RunAction, "state" | "running">): PicturePhase {
  if (action.state === "succeeded") return "done";
  if (action.state === "failed") return "failed";
  if (action.state === "cancelled" || action.state === "interrupted") return action.state;
  return "pending";
}

/** One slot per frame: empty while the call runs, afterwards only the pictures that arrived. */
export function pictureFrames(
  phase: PicturePhase,
  count: number,
  result: PictureResult | undefined,
): (SavedImage | undefined)[] {
  if (phase === "pending") return Array.from({ length: count }, () => undefined);
  return phase === "done" ? (result?.pictures ?? []) : [];
}

export function progressParts(
  images: readonly (ImageProgress | undefined)[] | undefined,
  elapsedMs: number,
): { stage: ImageProgress["stage"]; progress?: number; elapsedMs?: number } {
  const known = (images ?? []).flatMap((image) => image ?? []);
  const shares = known.flatMap((image) => image.progress ?? []);
  return {
    // Most services say nothing until the picture is ready; a queue is named only when one reports it.
    stage:
      known.length > 0 && known.every((image) => image.stage === "queued") ? "queued" : "drawing",
    ...(shares.length
      ? { progress: shares.reduce((sum, share) => sum + share, 0) / shares.length }
      : {}),
    ...(elapsedMs > ELAPSED_AFTER_MS ? { elapsedMs } : {}),
  };
}

const seen = new Map<string, number>();

/** When the interface first saw the call running; survives the row leaving the screen. */
export function firstSeen(id: string): number {
  const at = seen.get(id) ?? Date.now();
  seen.set(id, at);
  return at;
}
