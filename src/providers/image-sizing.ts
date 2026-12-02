import type { Protocol } from "../config/schema";

export type VisionSizingProfile = "openai-tile" | "openai-patch" | "anthropic" | "gemini";

export interface TargetImageSize {
  readonly width: number;
  readonly height: number;
  readonly profile: VisionSizingProfile;
  readonly estimatedTokens: number;
}

const MIN_RESIZE_EDGE = 256;
/** Never shrink more than 20% solely to cross a tile cliff. */
const TILE_CLIFF_MIN_SCALE = 0.8;

const OPENAI_PATCH_PREFIXES = [
  "gpt-5",
  "gpt-6",
  "gpt-7",
  "gpt-4.1-mini",
  "gpt-4.1-nano",
  "o4-mini",
];

export function visionSizingProfile(protocol: Protocol, modelId: string): VisionSizingProfile {
  if (protocol === "anthropic-messages") return "anthropic";
  if (protocol === "gemini") return "gemini";
  const normalized = modelId.trim().toLowerCase();
  const leaf = (normalized.split("/").at(-1) ?? "").trim();
  if (normalized.startsWith("anthropic/") || leaf.startsWith("claude")) return "anthropic";
  if (OPENAI_PATCH_PREFIXES.some((prefix) => leaf.startsWith(prefix))) return "openai-patch";
  return "openai-tile";
}

export function estimateImageTokens(
  width: number,
  height: number,
  profile: VisionSizingProfile,
): number {
  if (width <= 0 || height <= 0) return 0;
  if (profile === "openai-tile") {
    return 85 + 170 * Math.ceil(width / 512) * Math.ceil(height / 512);
  }
  if (profile === "openai-patch") {
    return Math.ceil(width / 32) * Math.ceil(height / 32);
  }
  if (profile === "anthropic") {
    return Math.ceil(width / 28) * Math.ceil(height / 28);
  }
  if (width <= 384 && height <= 384) return 258;
  return Math.ceil(width / 768) * Math.ceil(height / 768) * 258;
}

function scaled(width: number, height: number, scale: number): [number, number] {
  return [Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(height * scale))];
}

function snapTileCliff(
  width: number,
  height: number,
  tile: number,
  profile: VisionSizingProfile,
): [number, number] {
  const baseTokens = estimateImageTokens(width, height, profile);
  const candidates: Array<{ width: number; height: number; scale: number; tokens: number }> = [];

  if (width > tile && width % tile !== 0) {
    const targetW = Math.floor(width / tile) * tile;
    const scale = targetW / width;
    if (scale >= TILE_CLIFF_MIN_SCALE) {
      const targetH = Math.max(1, Math.round(height * scale));
      const tokens = estimateImageTokens(targetW, targetH, profile);
      if (tokens < baseTokens) candidates.push({ width: targetW, height: targetH, scale, tokens });
    }
  }
  if (height > tile && height % tile !== 0) {
    const targetH = Math.floor(height / tile) * tile;
    const scale = targetH / height;
    if (scale >= TILE_CLIFF_MIN_SCALE) {
      const targetW = Math.max(1, Math.round(width * scale));
      const tokens = estimateImageTokens(targetW, targetH, profile);
      if (tokens < baseTokens) candidates.push({ width: targetW, height: targetH, scale, tokens });
    }
  }

  candidates.sort((left, right) => left.tokens - right.tokens || right.scale - left.scale);
  const best = candidates[0];
  return best ? [best.width, best.height] : [width, height];
}

function snapPatchGrid(
  width: number,
  height: number,
  maxEdge: number,
  maxPixels: number,
  patch: number,
): [number, number] {
  const edgeScale = Math.min(1, maxEdge / Math.max(width, height));
  const areaScale = Math.min(1, Math.sqrt(maxPixels / (width * height)));
  const scale = Math.min(edgeScale, areaScale);
  let [nextW, nextH] = scale < 1 ? scaled(width, height, scale) : [width, height];
  if (nextW >= MIN_RESIZE_EDGE) nextW = Math.floor(nextW / patch) * patch;
  if (nextH >= MIN_RESIZE_EDGE) nextH = Math.floor(nextH / patch) * patch;
  return [Math.max(1, nextW), Math.max(1, nextH)];
}

/**
 * Computes optimal target dimensions for a provider's vision encoder.
 * Never upscales and leaves small images (<= 256 px on both sides) untouched.
 */
export function targetImageSize(
  width: number,
  height: number,
  protocol: Protocol,
  modelId: string,
): TargetImageSize {
  const profile = visionSizingProfile(protocol, modelId);
  if (width <= 0 || height <= 0 || Math.max(width, height) <= MIN_RESIZE_EDGE) {
    return {
      width,
      height,
      profile,
      estimatedTokens: estimateImageTokens(width, height, profile),
    };
  }

  let nextW = width;
  let nextH = height;

  if (profile === "openai-tile") {
    const boxScale = Math.min(1, 2048 / Math.max(nextW, nextH));
    if (boxScale < 1) [nextW, nextH] = scaled(nextW, nextH, boxScale);
    const shortScale = Math.min(1, 768 / Math.min(nextW, nextH));
    if (shortScale < 1) [nextW, nextH] = scaled(nextW, nextH, shortScale);
    [nextW, nextH] = snapTileCliff(nextW, nextH, 512, profile);
  } else if (profile === "openai-patch") {
    // 32px patches, 1536-patch budget (~1.57 MP) and 1536px long-edge ceiling.
    [nextW, nextH] = snapPatchGrid(nextW, nextH, 1536, 1536 * 32 * 32, 32);
  } else if (profile === "anthropic") {
    // 28px patches, 1568px long edge, 1092x1092 (1.19 MP / ~1521 tokens) optimal budget.
    [nextW, nextH] = snapPatchGrid(nextW, nextH, 1568, 1092 * 1092, 28);
  } else {
    // Gemini 768px tiles, 1536px (2-tile) long-edge ceiling + tile-cliff snapping.
    const edgeScale = Math.min(1, 1536 / Math.max(nextW, nextH));
    if (edgeScale < 1) [nextW, nextH] = scaled(nextW, nextH, edgeScale);
    [nextW, nextH] = snapTileCliff(nextW, nextH, 768, profile);
  }

  // Clamp strictly <= original to guarantee we never upscale.
  nextW = Math.min(width, Math.max(1, nextW));
  nextH = Math.min(height, Math.max(1, nextH));
  return {
    width: nextW,
    height: nextH,
    profile,
    estimatedTokens: estimateImageTokens(nextW, nextH, profile),
  };
}
