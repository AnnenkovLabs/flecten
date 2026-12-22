import {
  type InlineImage,
  InlineImageSchema,
  imageLabelAllocator,
} from "../../../../shared/inline-images";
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

function imageLabels(existing: readonly MentionSpan[], attachments: readonly Attachment[]) {
  return [
    ...attachments.flatMap((attachment) => attachment.inlineImageLabels ?? []),
    ...existing.filter((item) => item.kind === "image").map((item) => item.label),
  ];
}

export function imageMentions(
  files: readonly PickedFile[],
  existing: readonly MentionSpan[],
  attachments: readonly Attachment[] = [],
): MentionItem[] {
  const paths = new Set(existing.filter((item) => item.kind === "image").map((item) => item.path));
  const nextLabel = imageLabelAllocator(imageLabels(existing, attachments));
  const result: MentionItem[] = [];
  for (const file of files) {
    if (file.kind !== "image" || paths.has(file.path)) continue;
    result.push({ kind: "image", path: file.path, label: nextLabel() });
    paths.add(file.path);
  }
  return result;
}

/** A copied prompt can carry image labels from a different draft. */
export function pastedImageMentions(
  pasted: readonly MentionSpan[],
  existing: readonly MentionSpan[],
  attachments: readonly Attachment[],
): MentionSpan[] {
  const claim = imageLabelAllocator(imageLabels(existing, attachments), imageLabels(pasted, []));
  const byPath = new Map(
    existing.filter((item) => item.kind === "image").map((item) => [item.path, item.label]),
  );
  return pasted.map((item) => {
    if (
      item.kind !== "image" ||
      !item.label ||
      !InlineImageSchema.shape.label.safeParse(item.label).success
    )
      return item;
    const label = byPath.get(item.path) ?? claim(item.label);
    byPath.set(item.path, label);
    return { ...item, label };
  });
}

/** An asynchronous paste still belongs to its originating task after navigation. */
export function appendImageMentions(
  snapshot: PromptSnapshot,
  images: readonly MentionItem[],
): PromptSnapshot {
  let text = snapshot.text;
  const mentions = [...snapshot.mentions];
  // The same additions on the rich document, so its formatting survives the append.
  const added: import("@tiptap/core").JSONContent[] = [];
  for (const image of images) {
    if (text && !text.endsWith(" ") && !text.endsWith("\n")) {
      text += " ";
      added.push({ type: "text", text: " " });
    }
    const start = text.length;
    text += `@${image.path}`;
    mentions.push({ start, end: text.length, path: image.path, kind: "image", label: image.label });
    text += " ";
    added.push(
      { type: "mention", attrs: { path: image.path, kind: "image", label: image.label } },
      { type: "text", text: " " },
    );
  }
  const blocks = snapshot.doc?.content ?? [];
  const last = blocks.at(-1);
  if (last?.type !== "paragraph") return { text, mentions };
  const paragraph = { ...last, content: [...(last.content ?? []), ...added] };
  return { text, mentions, doc: { type: "doc", content: [...blocks.slice(0, -1), paragraph] } };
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
