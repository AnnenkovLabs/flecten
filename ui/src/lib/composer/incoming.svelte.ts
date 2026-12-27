import { describeDroppedFiles } from "../desktop";
import type { PickedFile } from "./attachments";
import { followDraft } from "./drafts.svelte";
import type { MentionSpan } from "./prompt-document";
import { keepThumbnail, shrink } from "./thumbnails.svelte";
import type { Attachment } from "./types";

type Card = Attachment & { task: string };

/** Dropped files on their way to the message: they have a card from the first moment. */
export class IncomingFiles {
  #cards = $state<Card[]>([]);

  of(task: string): Attachment[] {
    return this.#cards.filter((card) => card.task === task);
  }

  async receive(task: string, files: File[], attach: (task: string, files: PickedFile[]) => void) {
    const cards = files.map<Card>((file) => ({
      id: crypto.randomUUID(),
      task,
      name: file.name,
      size: file.size,
      kind: file.type.startsWith("image/") ? "image" : "file",
      pending: true,
    }));
    this.#cards.push(...cards);
    const ids = new Set(cards.map((card) => card.id));
    const end = followDraft(task, (to) => {
      for (const card of this.#cards) if (ids.has(card.id)) card.task = to;
    });
    const previews = files.map(async (file, index) => {
      const url = cards[index]?.kind === "image" ? await shrink(file) : undefined;
      const card = this.#cards.find((entry) => entry.id === cards[index]?.id);
      if (card && url) card.previewUrl = url;
      return url;
    });
    try {
      const { accepted } = await describeDroppedFiles(files);
      for (const [index, file] of accepted.entries()) {
        if (!file) continue;
        void previews[index]?.then((url) => url && keepThumbnail(file.path, url));
      }
      attach(
        end(),
        accepted.filter((file) => file !== undefined),
      );
    } finally {
      end();
      this.#cards = this.#cards.filter((card) => !ids.has(card.id));
    }
  }
}

/** Cards of the pictures that the text mentions. */
export function mentionedImages(mentions: readonly MentionSpan[]): Attachment[] {
  const seen = new Set<string>();
  return mentions.flatMap(({ kind, path, label }) => {
    if (kind !== "image" || seen.has(path)) return [];
    seen.add(path);
    const name = path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
    const card: Attachment = { id: `image:${path}`, path, name, size: 0, kind: "image" };
    if (label) card.inlineImageLabels = [label];
    return [card];
  });
}

/** Paths the message already has among the ones just added. */
export function repeatedPaths(
  files: readonly PickedFile[],
  attachments: readonly Attachment[],
  mentions: readonly MentionSpan[],
): string[] {
  const known = new Set([...attachments, ...mentions].map((entry) => entry.path));
  return files.map((file) => file.path).filter((path) => known.has(path));
}
