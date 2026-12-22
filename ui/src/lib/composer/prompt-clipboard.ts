import type { JSONContent } from "@tiptap/core";
import { Fragment, Node, type NodeType, type Schema, Slice } from "@tiptap/pm/model";
import type { Selection } from "@tiptap/pm/state";
import { z } from "zod";
import { type MentionSpan, promptContent } from "./prompt-document";
import { promptMarkdown } from "./prompt-markdown";

export const PROMPT_CLIPBOARD_TYPE = "application/x-flecten-prompt";

const mentionSchema = z.object({
  start: z.number().int().nonnegative(),
  end: z.number().int().nonnegative(),
  path: z.string().min(1).max(4096),
  kind: z.enum([
    "file",
    "image",
    "line",
    "folder",
    "selection",
    "symbol",
    "task",
    "pull-request",
    "mcp-resource",
  ]),
  label: z.string().max(512).optional(),
  context: z
    .object({
      kind: z.enum(["selection", "symbol", "task", "pull-request", "mcp-resource"]),
      source: z.string().max(4096),
      label: z.string().max(512),
      text: z.string().max(60000),
    })
    .optional(),
});

export const snapshotSchema = z
  .object({
    text: z.string().max(4_000_000),
    mentions: z.array(mentionSchema).max(5000),
    /** Checked against the editor's schema before use; a mismatch falls back to the text. */
    doc: z.custom<JSONContent>((value) => typeof value === "object" && value !== null).optional(),
  })
  .refine(({ text, mentions }) => {
    let previousEnd = 0;
    for (const mention of mentions) {
      if (
        mention.start < previousEnd ||
        mention.end > text.length ||
        mention.end <= mention.start ||
        text.slice(mention.start, mention.end) !== `@${mention.path}`
      )
        return false;
      previousEnd = mention.end;
    }
    return true;
  });

/** The selection as a document of its own, and the Markdown it reads as. */
export function copiedSelection(selection: Selection): {
  content: Fragment;
  slice: Slice;
  text: string;
  mentions: MentionSpan[];
} {
  const { $from, $to } = selection;
  const schema: Schema = $from.doc.type.schema;
  const paragraph = schema.nodes.paragraph as NodeType;
  // Within one block only the words are copied, not the heading or list around them.
  const within = $from.sameParent($to) && $from.parent.isTextblock;
  const slice = within
    ? new Slice($from.doc.slice($from.pos, $to.pos).content, 0, 0)
    : selection.content();
  const first = slice.content.firstChild;
  if (within && $from.parent.type.spec.code) {
    const text = $from.parent.textBetween($from.parentOffset, $to.parentOffset);
    return { content: slice.content, slice, text, mentions: [] };
  }
  const blocks = first?.isInline
    ? Fragment.from(paragraph.create(null, slice.content))
    : first?.type.name === "tableRow"
      ? Fragment.from((schema.nodes.table as NodeType).create(null, slice.content))
      : slice.content;
  const { text, mentions } = promptMarkdown(schema.topNodeType.create(null, blocks));
  return { content: within ? slice.content : blocks, slice, text, mentions };
}

/** Our own clipboard entry, accepted only when it matches the plain text next to it. */
export function readPromptClipboard(
  schema: Schema,
  raw: string,
  plainText: string,
): { slice: Slice; mentions: MentionSpan[] } | null {
  try {
    const value = JSON.parse(raw);
    const result = snapshotSchema.safeParse(value);
    if (!result.success || result.data.text !== plainText) return null;
    // A copy made before 0.2.10 carries only its text and chips.
    const slice = value.slice
      ? Slice.fromJSON(schema, value.slice)
      : new Slice(
          Node.fromJSON(schema, promptContent(plainText, result.data.mentions as MentionSpan[]))
            .content,
          1,
          1,
        );
    slice.content.descendants((node: Node) => void node.check());
    return { slice, mentions: result.data.mentions as MentionSpan[] };
  } catch {
    return null;
  }
}
