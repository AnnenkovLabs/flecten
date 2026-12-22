import type { ImageAspectRatio } from "../../shared/image-generation";

const MAX_EDGE = 3840;
const AREAS = { "1K": 1024 * 1024, "2K": 2048 * 2048, "4K": 3840 * 2160 };

export function frameSize(
  aspectRatio: ImageAspectRatio | undefined,
  resolution: "1K" | "2K" | "4K" | undefined,
  fallback: "1K" | "2K" = "1K",
): { width: number; height: number } {
  const [horizontal = 1, vertical = 1] = (aspectRatio ?? "1:1").split(":").map(Number);
  const ratio = horizontal / vertical;
  const width = Math.sqrt(AREAS[resolution ?? fallback] * ratio);
  const height = width / ratio;

  if (width > MAX_EDGE) {
    return { width: MAX_EDGE, height: Math.floor(MAX_EDGE / (ratio * 16)) * 16 };
  }
  if (height > MAX_EDGE) {
    return { width: Math.floor((MAX_EDGE * ratio) / 16) * 16, height: MAX_EDGE };
  }

  const roundedWidth = Math.round(width / 16) * 16;
  const roundedHeight = Math.round(height / 16) * 16;
  if (roundedWidth * roundedHeight > AREAS["4K"]) {
    return { width: Math.floor(width / 16) * 16, height: Math.floor(height / 16) * 16 };
  }
  return { width: roundedWidth, height: roundedHeight };
}
