import type { InlineImage } from "../../../shared/inline-images";
import type { MessageImage } from "./message-types";

export interface EventAttachmentRef {
  id: string;
  mediaType: string;
  bytes: number;
  name?: string | undefined;
  inline?:
    | {
        start: number;
        path: string;
        label?: string | undefined;
        adjacent?: string | undefined;
      }
    | undefined;
}

export type MessageSegment =
  | { kind: "text"; text: string }
  | { kind: "image"; image: MessageImage; index: number };

export interface SplitMessageImages {
  segments: MessageSegment[];
  trailing: Array<{ image: MessageImage; index: number }>;
  gallery: MessageImage[];
}

function fileNameFromPath(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1) || path;
}

/** Optimistic image tags built from composer inline mentions before session.started arrives. */
export function messageImagesFromInline(
  text: string,
  inlineImages: readonly InlineImage[] | undefined,
): MessageImage[] {
  if (!inlineImages?.length) return [];
  return inlineImages.map((chip, index) => {
    const tokenEnd = chip.start + 1 + chip.path.length;
    const adjacent = text.charAt(tokenEnd);
    const name = fileNameFromPath(chip.path);
    return {
      path: chip.path,
      label: chip.label ?? `Image ${index + 1}`,
      name,
      inline: {
        start: chip.start,
        path: chip.path,
        ...(chip.label ? { label: chip.label } : {}),
        ...(adjacent.trim() ? { adjacent } : {}),
      },
    };
  });
}

/** Durable image metadata extracted from session.started, steer.applied, or SessionState queue items. */
export function messageImagesFromAttachments(
  attachments: readonly EventAttachmentRef[] | undefined,
): MessageImage[] {
  if (!attachments?.length) return [];
  const images: MessageImage[] = [];
  for (const ref of attachments) {
    if (!ref.mediaType.startsWith("image/")) continue;
    const fallbackName =
      ref.name ?? (ref.inline?.path ? fileNameFromPath(ref.inline.path) : undefined);
    images.push({
      attachmentId: ref.id,
      ...(ref.inline?.path ? { path: ref.inline.path } : {}),
      label: ref.inline?.label ?? fallbackName ?? `Image ${images.length + 1}`,
      ...(fallbackName ? { name: fallbackName } : {}),
      mediaType: ref.mediaType,
      bytes: ref.bytes,
      ...(ref.inline
        ? {
            inline: {
              start: ref.inline.start,
              path: ref.inline.path,
              ...(ref.inline.label ? { label: ref.inline.label } : {}),
              ...(ref.inline.adjacent ? { adjacent: ref.inline.adjacent } : {}),
            },
          }
        : {}),
    });
  }
  return images;
}

/**
 * Deterministic token locator mirroring src/core/inline-images.ts without regexes:
 * resolves the exact bound @path coordinate, or a unique shifted occurrence with the same boundary.
 */
function anchorPosition(content: string, chip: NonNullable<MessageImage["inline"]>): number {
  const token = `@${chip.path}`;
  const boundary = (start: number): boolean => {
    const next = content.charAt(start + token.length);
    return !next.trim() || next === chip.adjacent;
  };
  if (content.startsWith(token, chip.start) && boundary(chip.start)) return chip.start;
  let match = -1;
  for (let i = content.indexOf(token); i >= 0; i = content.indexOf(token, i + 1)) {
    if (!boundary(i)) continue;
    if (match !== -1) return -1;
    match = i;
  }
  return match;
}

/**
 * Splits a verbatim user message into plain text segments and clickable inline photo tags,
 * plus any trailing non-inline image attachments, and builds a unified reading-order gallery.
 */
export function splitMessageImages(
  text: string,
  images: readonly MessageImage[] | undefined,
): SplitMessageImages {
  if (!images?.length) {
    return {
      segments: text ? [{ kind: "text", text }] : [],
      trailing: [],
      gallery: [],
    };
  }
  const anchors: Array<{
    start: number;
    end: number;
    image: MessageImage;
  }> = [];
  for (const image of images) {
    if (!image.inline) continue;
    const start = anchorPosition(text, image.inline);
    if (start < 0) continue;
    anchors.push({ start, end: start + 1 + image.inline.path.length, image });
  }
  anchors.sort((a, b) => a.start - b.start);

  const segments: MessageSegment[] = [];
  const gallery: MessageImage[] = [];
  const placed = new Set<MessageImage>();
  let cursor = 0;

  for (const anchor of anchors) {
    if (anchor.start < cursor) continue;
    if (anchor.start > cursor) {
      segments.push({ kind: "text", text: text.slice(cursor, anchor.start) });
    }
    const index = gallery.push(anchor.image) - 1;
    segments.push({ kind: "image", image: anchor.image, index });
    placed.add(anchor.image);
    cursor = anchor.end;
  }
  if (cursor < text.length) {
    segments.push({ kind: "text", text: text.slice(cursor) });
  }

  const trailing: Array<{ image: MessageImage; index: number }> = [];
  for (const image of images) {
    if (placed.has(image)) continue;
    const index = gallery.push(image) - 1;
    trailing.push({ image, index });
  }
  return { segments, trailing, gallery };
}

/** Human-readable display text replacing bound @path tokens with short image labels. */
export function messageDisplayText(
  text: string,
  images: readonly MessageImage[] | undefined,
): string {
  if (!images?.length) return text;
  const { segments } = splitMessageImages(text, images);
  return segments.map((part) => (part.kind === "text" ? part.text : part.image.label)).join("");
}

/** Extracts durable image metadata from a session.started or steer.applied event payload. */
export function eventMessageImages(event: {
  attachments?: readonly EventAttachmentRef[] | undefined;
  attachmentSnapshot?: { media?: readonly EventAttachmentRef[] | undefined } | undefined;
}): MessageImage[] {
  return messageImagesFromAttachments(event.attachments ?? event.attachmentSnapshot?.media);
}

/** First-line task title with bound inline image tokens replaced by their short labels. */
export function promptTitle(text: string, images: readonly MessageImage[] | undefined): string {
  return messageDisplayText(text, images).split("\n")[0]?.slice(0, 72) ?? "";
}

/** Upgrades an optimistic user message item with durable session attachment metadata. */
export function patchMessageImages(
  items: readonly import("./types").ThreadItem[],
  messageId: string,
  images: MessageImage[],
): void {
  if (!images.length) return;
  const item = items.find((entry) => entry.kind === "message" && entry.id === messageId);
  if (item?.kind === "message") item.images = images;
}
