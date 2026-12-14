import type { InlineImage } from "../../shared/inline-images";
import type { ImagePart, UserMessage } from "./types";

type BoundChip = NonNullable<ImagePart["inline"]>;

/** A position cannot grant file access. Only a separately loaded image may own a chip. */
export function inlineImageFor(
  source: { text: string; images: readonly InlineImage[] } | undefined,
  path: string,
): BoundChip | undefined {
  if (!source) return;
  const chip = source.images.find(
    (image) => image.path === path && source.text.startsWith(`@${path}`, image.start),
  );
  if (!chip) return;
  // Chips can touch punctuation or another atom. Retain the actual boundary, not a guessed file extension.
  const adjacent = source.text.charAt(chip.start + 1 + path.length);
  return adjacent.trim() ? { ...chip, adjacent } : chip;
}

/**
 * A hook, translation or text-only edit can shift an already bound chip. Relocate only
 * its exact, unique source token; ambiguous or removed anchors become normal attachments.
 * Never infer attachments or numbers from arbitrary prose, filenames or basenames.
 */
function position(content: string, chip: BoundChip): number {
  const token = `@${chip.path}`;
  const boundary = (start: number) => {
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

/** One ordering rule for native provider parts and the text-only vision view. */
export function userContentParts<T>(
  message: UserMessage,
  text: (value: string) => T,
  media: (image: ImagePart, inline: boolean) => T,
): T[] {
  const { content, images = [] } = message;
  const anchors = images.flatMap((image) => {
    if (!image.inline || !image.mediaType.startsWith("image/")) return [];
    const start = position(content, image.inline);
    return start < 0 ? [] : [{ start, image, chip: image.inline }];
  });
  anchors.sort((a, b) => a.start - b.start);
  const output: T[] = [];
  const placed = new Set<ImagePart>();
  let cursor = 0;
  for (const { start, image, chip } of anchors) {
    if (start < cursor) continue;
    const prefix = content.slice(cursor, start) + (chip.label ? `${chip.label}:` : "");
    if (prefix) output.push(text(prefix));
    output.push(media(image, true));
    placed.add(image);
    cursor = start + 1 + chip.path.length;
  }
  if (cursor < content.length || !images.length) output.push(text(content.slice(cursor)));
  for (const image of images) if (!placed.has(image)) output.push(media(image, false));
  return output;
}
