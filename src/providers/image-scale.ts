import { createHash } from "node:crypto";
import type { Protocol } from "../config/schema";
import { MAX_ATTACHMENT_BYTES } from "../core/attachment-reference";
import { imageMediaType } from "../core/image";
import { imageDimensions } from "../core/media";
import type { ImagePart, Message } from "../core/types";
import { HarnessError } from "../errors";
import { resizeEncodedImage } from "./image-codec";
import { jpegExifOrientation, orientedDimensions } from "./image-exif";
import { estimateImageTokens, targetImageSize } from "./image-sizing";
import type { ModelRequest } from "./types";

interface CachedImage {
  readonly data: string;
  readonly mediaType: string;
  readonly estimatedTokens: number;
}

/**
 * Anthropic API / Bedrock cap base64 image payloads at 5 MB (~3.75 MiB raw bytes).
 * Other protocols cap at 5 MiB raw to prevent 413 gateway rejections.
 */
const ANTHROPIC_MAX_RAW_BYTES = 3_750_000;
const DEFAULT_MAX_RAW_BYTES = Math.min(MAX_ATTACHMENT_BYTES, 5 * 1024 * 1024);
/** Hard cap on inline images per request so long sessions never hit 20-image gateway/API walls. */
export const MAX_INLINE_IMAGES = 16;

const CACHE_LIMIT = 64;
const cache = new Map<string, CachedImage>();

function cacheGet(key: string): CachedImage | undefined {
  const hit = cache.get(key);
  if (!hit) return undefined;
  cache.delete(key);
  cache.set(key, hit);
  return hit;
}

function cacheSet(key: string, value: CachedImage): void {
  if (cache.size >= CACHE_LIMIT) {
    const oldest = cache.keys().next().value;
    if (oldest) cache.delete(oldest);
  }
  cache.set(key, value);
}

export function isAnthropicImageTarget(protocol: Protocol, modelId = ""): boolean {
  if (protocol === "anthropic-messages") return true;
  const normalized = modelId.trim().toLowerCase();
  const leaf = (normalized.split("/").at(-1) ?? "").trim();
  return normalized.startsWith("anthropic/") || leaf.startsWith("claude");
}

export function maxImageRawBytes(protocol: Protocol, modelId = ""): number {
  return isAnthropicImageTarget(protocol, modelId)
    ? ANTHROPIC_MAX_RAW_BYTES
    : DEFAULT_MAX_RAW_BYTES;
}

/**
 * Scales a PNG or JPEG image part to the provider's optimal vision dimensions and byte ceiling,
 * correcting mismatched extension-based MIME types and EXIF orientation along the way.
 * Original session attachments stay untouched; scaled copies cache by content hash + profile.
 */
export function scaleImagePart(
  part: ImagePart,
  protocol: Protocol,
  modelId: string,
  maxBytesOverride?: number,
): ImagePart {
  if (!part.mediaType.startsWith("image/")) return part;
  const bytes = Buffer.from(part.data, "base64");
  const actualType = imageMediaType(bytes);
  const effectiveType = actualType ?? part.mediaType;
  const correctedPart =
    effectiveType !== part.mediaType ? { ...part, mediaType: effectiveType } : part;

  if (effectiveType !== "image/png" && effectiveType !== "image/jpeg") return correctedPart;
  const rawSize = imageDimensions(bytes, effectiveType);
  if (!rawSize) return correctedPart;

  const orientation = effectiveType === "image/jpeg" ? jpegExifOrientation(bytes) : 1;
  const [width, height] = orientedDimensions(rawSize[0], rawSize[1], orientation);
  const target = targetImageSize(width, height, protocol, modelId);
  const maxBytes = maxBytesOverride ?? maxImageRawBytes(protocol, modelId);

  const needsResize = target.width < width || target.height < height;
  const needsOrientation = orientation > 1;
  const exceedsBytes = bytes.length > maxBytes;
  if (!needsResize && !needsOrientation && !exceedsBytes) return correctedPart;

  const key = createHash("sha256")
    .update(bytes)
    .update(`:${effectiveType}:${target.profile}:${target.width}x${target.height}:${maxBytes}`)
    .digest("hex");
  const cached = cacheGet(key);
  if (cached) {
    return { ...correctedPart, ...cached };
  }

  const encoded = resizeEncodedImage(bytes, effectiveType, target.width, target.height, maxBytes);
  if (!encoded || encoded.bytes.length === 0 || encoded.bytes.length > MAX_ATTACHMENT_BYTES) {
    return correctedPart;
  }

  const finalSize = imageDimensions(encoded.bytes, encoded.mediaType);
  const estimatedTokens = finalSize
    ? estimateImageTokens(finalSize[0], finalSize[1], target.profile)
    : target.estimatedTokens;
  const entry: CachedImage = {
    data: encoded.bytes.toString("base64"),
    mediaType: encoded.mediaType,
    estimatedTokens,
  };
  cacheSet(key, entry);
  return { ...correctedPart, ...entry };
}

export function scaleRequestImages(
  request: ModelRequest,
  protocol: Protocol,
  maxInlineImages = MAX_INLINE_IMAGES,
): ModelRequest {
  const modelId = request.apiModel ?? request.model;
  const maxBytes = maxImageRawBytes(protocol, modelId);
  const anthropicTarget = isAnthropicImageTarget(protocol, modelId);
  let lastUserIndex = -1;
  let totalImages = 0;
  for (let i = 0; i < request.messages.length; i += 1) {
    const message = request.messages[i];
    if (message?.role !== "user") continue;
    if (!message.synthetic && !message.ephemeral) lastUserIndex = i;
    if (!message.images?.length) continue;
    for (const part of message.images) {
      if (part.mediaType.startsWith("image/")) totalImages += 1;
    }
  }
  let dropRemaining = Math.max(0, totalImages - maxInlineImages);
  let changed = false;

  const messages: Message[] = request.messages.map((message, msgIndex) => {
    if (message.role !== "user" || !message.images?.length) return message;
    let messageChanged = false;
    const kept: ImagePart[] = [];
    const omittedNotes: string[] = [];
    const isHistorical = lastUserIndex >= 0 && msgIndex < lastUserIndex;

    for (const image of message.images) {
      if (image.mediaType.startsWith("image/") && dropRemaining > 0) {
        dropRemaining -= 1;
        messageChanged = true;
        const label = image.name ?? "image";
        const ref = image.path ? ` (use read on "${image.path}" to inspect again)` : "";
        omittedNotes.push(
          `[Earlier image "${label}" omitted to stay within provider image limit${ref}]`,
        );
        continue;
      }
      const next = scaleImagePart(image, protocol, modelId);
      if (next.mediaType.startsWith("image/")) {
        const label = next.name ?? "image";
        const ref = next.path ? ` (use read on "${next.path}" to inspect again)` : "";
        if (anthropicTarget && next.mediaType === "image/avif") {
          if (isHistorical) {
            messageChanged = true;
            omittedNotes.push(
              `[Earlier image "${label}" omitted: Anthropic does not accept AVIF images${ref}]`,
            );
            continue;
          }
          throw new HarnessError(
            "invalid_input",
            `Anthropic does not accept AVIF images (${label}). Convert it to PNG, JPEG, WebP, or GIF before attaching.`,
          );
        }
        const rawBytes = Buffer.from(next.data, "base64").length;
        if (rawBytes > maxBytes) {
          const sizeMb = (rawBytes / 1_000_000).toFixed(2);
          const limitMb = (maxBytes / 1_000_000).toFixed(2);
          if (isHistorical) {
            messageChanged = true;
            omittedNotes.push(
              `[Earlier image "${label}" omitted: ${sizeMb} MB exceeds the ${limitMb} MB provider limit and could not be resized${ref}]`,
            );
            continue;
          }
          throw new HarnessError(
            "invalid_input",
            `Image "${label}" (${sizeMb} MB) exceeds the ${limitMb} MB provider image limit and could not be resized. Convert or compress it before attaching.`,
          );
        }
      }
      if (next !== image) messageChanged = true;
      kept.push(next);
    }
    if (!messageChanged) return message;
    changed = true;
    const { images: _old, ...rest } = message;
    const content =
      omittedNotes.length > 0
        ? [message.content, ...omittedNotes].filter((part) => part.length > 0).join("\n\n")
        : message.content;
    return { ...rest, content, ...(kept.length > 0 ? { images: kept } : {}) };
  });
  return changed ? { ...request, messages } : request;
}
