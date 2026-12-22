import { readImage } from "../desktop";
import { sessionMediaUrl, workspaceMediaUrl } from "../ide/media-url";
import type { MessageImage } from "../message-types";
import { type RotationDegrees, rotatedSize } from "./geometry";

export interface LoadedViewerImage {
  element: HTMLImageElement;
  src: string;
  size: number;
}

function loadHtmlImage(src: string, crossOrigin: boolean): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    if (crossOrigin) img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("decode_failed"));
    img.src = src;
  });
}

/**
 * Loads a message image from durable session storage first (survives restarts and temp cleanup),
 * falling back to the local file path when optimistic or running outside Electron.
 */
export async function loadMessageImage(
  image: MessageImage,
  sessionId: string | null | undefined,
): Promise<LoadedViewerImage> {
  if (image.attachmentId && sessionId && sessionId !== "current") {
    const url = sessionMediaUrl(sessionId, image.attachmentId);
    try {
      const element = await loadHtmlImage(url, true);
      return { element, src: url, size: image.bytes ?? 0 };
    } catch {
      // Fall through to local path when running outside Electron or before session flush.
    }
  }
  if (image.path) {
    // The shell reads only full paths; a project-relative one is served from the workspace.
    const { path } = image;
    if (!path.startsWith("/") && !path.startsWith("\\") && path[1] !== ":") {
      const url = workspaceMediaUrl(path);
      try {
        // shortcut: workspace media sends no CORS header, so the lightbox cannot copy this fallback's pixels.
        return { element: await loadHtmlImage(url, false), src: url, size: image.bytes ?? 0 };
      } catch {
        // Not in the workspace: a remote upload is read by its path below.
      }
    }
    const loaded = await readImage(image.path);
    if (loaded?.dataUrl) {
      const element = await loadHtmlImage(loaded.dataUrl, false);
      return { element, src: loaded.dataUrl, size: loaded.size };
    }
  }
  throw new Error("load_failed");
}

/** Renders the current oriented view of an image into a PNG Blob for clipboard copy or download. */
export async function renderTransformedBlob(
  img: HTMLImageElement,
  rotation: RotationDegrees,
  flipX: boolean,
  flipY: boolean,
): Promise<Blob> {
  const { width, height } = rotatedSize(img.naturalWidth, img.naturalHeight, rotation);
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, width);
  canvas.height = Math.max(1, height);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("canvas_unavailable");
  ctx.translate(canvas.width / 2, canvas.height / 2);
  ctx.rotate((rotation * Math.PI) / 180);
  ctx.scale(flipX ? -1 : 1, flipY ? -1 : 1);
  ctx.drawImage(img, -img.naturalWidth / 2, -img.naturalHeight / 2);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("export_failed");
  return blob;
}

export function downloadFileName(image: MessageImage): string {
  const base = image.name || image.label || "image";
  const clean = base.replaceAll("/", "_").replaceAll("\\", "_");
  return clean.includes(".") ? clean : `${clean}.png`;
}
