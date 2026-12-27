import { SvelteMap } from "svelte/reactivity";
import { readImage } from "../desktop";

/** Twice the size of the picture on a card, for dense screens. */
const EDGE = 112;
const KEPT = 200;

const thumbnails = new SvelteMap<string, string>();
const asked = new Set<string>();

/** A small copy that covers the card, so a 40-megapixel photo costs a few kilobytes. */
export async function shrink(source: Blob | HTMLImageElement): Promise<string | undefined> {
  try {
    const full = await createImageBitmap(source);
    const scale = Math.min(1, EDGE / Math.min(full.width, full.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(full.width * scale));
    canvas.height = Math.max(1, Math.round(full.height * scale));
    canvas.getContext("2d")?.drawImage(full, 0, 0, canvas.width, canvas.height);
    full.close();
    return canvas.toDataURL("image/webp", 0.85);
  } catch {
    // Not a picture this window can draw: the card keeps its icon.
    return undefined;
  }
}

export function keepThumbnail(path: string, url: string): void {
  const oldest = thumbnails.size >= KEPT ? thumbnails.keys().next().value : undefined;
  if (oldest !== undefined) {
    thumbnails.delete(oldest);
    asked.delete(oldest);
  }
  asked.add(path);
  thumbnails.set(path, url);
}

export const thumbnailOf = (path: string): string | undefined => thumbnails.get(path);

/** Reads the picture behind a path once. */
export async function loadThumbnail(path: string): Promise<void> {
  if (asked.has(path)) return;
  asked.add(path);
  const loaded = await readImage(path).catch(() => null);
  if (!loaded) return;
  const image = new Image();
  image.src = loaded.dataUrl;
  const url = await image.decode().then(
    () => shrink(image),
    () => undefined,
  );
  if (url) keepThumbnail(path, url);
}
