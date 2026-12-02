import { z } from "zod";
import {
  AttachmentReferenceSchema,
  MAX_ATTACHMENT_BYTES,
  MAX_ATTACHMENT_FILES,
} from "../core/attachment-reference";
import { estimateMedia } from "../core/media";
import type { ImagePart } from "../core/types";
import { isObject } from "../util/json";

const MAX_BASE64_CHARS = Math.ceil(MAX_ATTACHMENT_BYTES / 3) * 4;

function isAsciiLetter(code: number): boolean {
  return (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
}

function isAsciiDigit(code: number): boolean {
  return code >= 48 && code <= 57;
}

function isValidMimeFormat(value: string): boolean {
  const slash = value.indexOf("/");
  if (slash <= 0 || slash !== value.lastIndexOf("/") || slash === value.length - 1) return false;
  for (let i = 0; i < slash; i += 1) {
    if (!isAsciiLetter(value.charCodeAt(i))) return false;
  }
  const firstSub = value.charCodeAt(slash + 1);
  if (!isAsciiLetter(firstSub) && !isAsciiDigit(firstSub)) return false;
  for (let i = slash + 2; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (!isAsciiLetter(code) && !isAsciiDigit(code) && code !== 46 && code !== 43 && code !== 45)
      return false;
  }
  return true;
}

function stripAsciiWhitespace(value: string): string {
  let out = "";
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code !== 32 && code !== 9 && code !== 10 && code !== 13 && code !== 12 && code !== 11) {
      out += value[i];
    }
  }
  return out;
}

const RawMedia = z
  .object({
    type: z.enum(["image", "audio"]),
    mimeType: z.string().refine(isValidMimeFormat, "MCP media has an invalid MIME type"),
    data: z.string().min(1),
  })
  .refine(
    (value) => value.mimeType.toLowerCase().startsWith(`${value.type}/`),
    "MCP media type does not match its MIME type",
  );

/** Binary payloads are validated and stored separately; they never enter JSONL or text logs. */
export function mcpMedia(content: unknown): ImagePart[] {
  if (!Array.isArray(content)) return [];
  const blocks = content.filter(
    (block) => isObject(block) && (block.type === "image" || block.type === "audio"),
  );
  if (blocks.length > MAX_ATTACHMENT_FILES)
    throw new Error(`MCP returned more than ${MAX_ATTACHMENT_FILES} media attachments`);
  const parts: ImagePart[] = [];
  for (const block of blocks) {
    const media = RawMedia.parse(block);
    const normalized = stripAsciiWhitespace(media.data);
    if (normalized.length === 0 || normalized.length > MAX_BASE64_CHARS)
      throw new Error("MCP media is oversized or has invalid base64");
    const bytes = Buffer.from(normalized, "base64");
    if (bytes.length > MAX_ATTACHMENT_BYTES || bytes.toString("base64") !== normalized)
      throw new Error("MCP media is oversized or has invalid base64");
    const supported = AttachmentReferenceSchema.shape.mediaType.safeParse(
      media.mimeType.toLowerCase(),
    );
    // Valid non-allowlisted MIME types (e.g. image/svg+xml, audio/mp3) degrade to the text placeholder.
    if (!supported.success) continue;
    parts.push({
      mediaType: supported.data,
      data: normalized,
      estimatedTokens: estimateMedia(bytes, supported.data),
    });
  }
  return parts;
}
