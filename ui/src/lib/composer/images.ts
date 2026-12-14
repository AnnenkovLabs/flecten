import { type InlineImage, InlineImageSchema } from "../../../../shared/inline-images";
import type { ImageTarget } from "../image-editor/types";
import type { PickedFile } from "./attachments";
import type { ContextReference } from "./context-types";
import type { MentionSpan, PromptSnapshot } from "./prompt-document";
import type { Attachment, MentionItem } from "./types";

function fileNameFromPath(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1) || path;
}

export function imageTargetFromMention(path: string, label: string): ImageTarget {
  return { path, label: label || fileNameFromPath(path), name: fileNameFromPath(path) };
}

export function imageTargetFromAttachment(attachment: Attachment): ImageTarget | null {
  if (attachment.kind !== "image" || (!attachment.path && !attachment.previewUrl)) return null;
  return {
    attachmentId: attachment.id,
    path: attachment.path,
    previewUrl: attachment.previewUrl,
    label: attachment.name,
    name: attachment.name,
  };
}

export function replaceImageAttachment(
  attachments: readonly Attachment[],
  target: ImageTarget,
  saved: PickedFile,
  previewUrl: string,
): Attachment[] {
  return attachments.map((entry) =>
    entry.id === target.attachmentId
      ? { ...entry, path: saved.path, size: saved.size, previewUrl }
      : entry,
  );
}

export function imageMentions(
  files: readonly PickedFile[],
  existing: readonly MentionSpan[],
): MentionItem[] {
  const paths = new Set(existing.filter((item) => item.kind === "image").map((item) => item.path));
  const labels = new Set(
    existing.filter((item) => item.kind === "image").map((item) => item.label),
  );
  const result: MentionItem[] = [];
  let index = 1;
  for (const file of files) {
    if (file.kind !== "image" || paths.has(file.path)) continue;
    while (labels.has(`Image ${index}`)) index++;
    const label = `Image ${index++}`;
    result.push({ kind: "image", path: file.path, label });
    labels.add(label);
    paths.add(file.path);
  }
  return result;
}

/** An asynchronous paste still belongs to its originating task after navigation. */
export function appendImageMentions(
  snapshot: PromptSnapshot,
  images: readonly MentionItem[],
): PromptSnapshot {
  let text = snapshot.text;
  const mentions = [...snapshot.mentions];
  for (const image of images) {
    if (text && !text.endsWith(" ") && !text.endsWith("\n")) text += " ";
    const start = text.length;
    text += `@${image.path}`;
    mentions.push({ start, end: text.length, path: image.path, kind: "image", label: image.label });
    text += " ";
  }
  return { text, mentions };
}

/** Snapshot just the atom metadata, never the binary or an editor/DOM position. */
export function inlineImageMentions(mentions: readonly MentionSpan[], offset = 0): InlineImage[] {
  return mentions.flatMap(({ start, path, kind, label }) => {
    if (kind !== "image") return [];
    // Older cards used arbitrary file names as chip labels. Never insert those as prompt text.
    const visible = InlineImageSchema.shape.label.safeParse(label);
    return [
      {
        start: start + offset,
        path,
        ...(visible.success && visible.data ? { label: visible.data } : {}),
      },
    ];
  });
}

export function promptAttachments(
  attachments: string[],
  contexts: ContextReference[],
  inlineImages: InlineImage[],
) {
  return {
    ...(attachments.length ? { attachments } : {}),
    ...(contexts.length ? { contexts } : {}),
    ...(inlineImages.length ? { inlineImages } : {}),
  };
}
