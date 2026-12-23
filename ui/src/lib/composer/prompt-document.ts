import { getSchema, type JSONContent } from "@tiptap/core";
import { Node, type Schema } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { splitLinks } from "../link-tags/tag";
import type { ContextReference } from "./context-types";
import { recallFormatted } from "./formatted";
import { promptMarkdown } from "./prompt-markdown";
import { promptNodes } from "./prompt-schema";
import type { MentionKind } from "./types";

export interface MentionSpan {
  start: number;
  end: number;
  path: string;
  kind: MentionKind;
  context?: ContextReference | undefined;
  label?: string | undefined;
}

export interface PromptSnapshot {
  /** The Markdown that is sent. */
  text: string;
  mentions: MentionSpan[];
  /** The rich document behind the text, kept only when the text alone would lose something. */
  doc?: JSONContent | undefined;
}

let shared: Schema | undefined;
export function promptSchema(): Schema {
  shared ??= getSchema(promptNodes);
  return shared;
}

export function promptSnapshot(doc: Node): PromptSnapshot {
  const { text, mentions, formatted, dictated } = promptMarkdown(doc);
  return { text, mentions, ...(formatted || dictated ? { doc: doc.toJSON() } : {}) };
}

/** A large text is split into blocks of whole lines, so typing and painting stay local. */
const CHUNK_LINES = 40;
const CHUNK_CHARS = 4_000;

/** Plain text as the document: every character literal, mentions and web addresses as chips. */
export function promptContent(text: string, mentions: readonly MentionSpan[] = []): JSONContent {
  const blocks: JSONContent[] = [];
  let content: JSONContent[] = [];
  let pending = "";
  let lines = 0;
  let chars = 0;
  let next = 0;
  let at = 0;
  const flushText = () => {
    for (const part of splitLinks(pending)) {
      content.push(
        part.href === undefined
          ? { type: "text", text: part.text }
          : { type: "address", attrs: { href: part.href } },
      );
    }
    pending = "";
  };
  const flushBlock = () => {
    flushText();
    blocks.push({ type: "paragraph", content });
    content = [];
    lines = 0;
    chars = 0;
  };
  for (const line of text.split("\n")) {
    if (lines === CHUNK_LINES || chars >= CHUNK_CHARS) flushBlock();
    if (lines) pending += "\n";
    let cursor = 0;
    for (let mention = mentions[next]; mention; mention = mentions[next]) {
      const start = mention.start - at;
      const end = mention.end - at;
      if (start >= line.length) break;
      next += 1;
      if (start < cursor || text.slice(mention.start, mention.end) !== `@${mention.path}`) continue;
      pending += line.slice(cursor, start);
      flushText();
      content.push({
        type: "mention",
        attrs: {
          path: mention.path,
          kind: mention.kind,
          context: mention.context,
          label: mention.label,
        },
      });
      cursor = end;
    }
    pending += line.slice(cursor);
    lines += 1;
    chars += line.length;
    at += line.length + 1;
  }
  flushBlock();
  return { type: "doc", content: blocks };
}

/** A stored rich document is used only when it is valid and still says exactly this text. */
function readDoc(json: unknown, text: string): Node | null {
  if (!json) return null;
  try {
    const doc = Node.fromJSON(promptSchema(), json);
    doc.check();
    return promptMarkdown(doc).text === text ? doc : null;
  } catch {
    return null;
  }
}

/** The document of a sent message, when the composer formatted it or put tags into it. */
export function formattedDoc(text: string): Node | null {
  const doc = readDoc(recallFormatted(text), text);
  if (!doc) return null;
  const { formatted, mentions } = promptMarkdown(doc);
  return formatted || mentions.some(isTag) ? doc : null;
}

/** A picture is drawn by its message; every other mention is a tag in the text. */
const isTag = (mention: MentionSpan) => mention.kind !== "image";

/** What to remember of a message being sent, so that it shows its formatting and its tags. */
export function sentDoc({ text, mentions, doc }: PromptSnapshot): JSONContent | undefined {
  return doc ?? (mentions.some(isTag) ? promptContent(text, mentions) : undefined);
}

/** Past this a plain message is drawn in blocks the browser can skip while off screen. */
const BULK_TEXT = 20_000;

/** A long plain text as blocks of whole lines, each keeping its own line ends. */
export function lineBlocks(text: string): { text: string; lines: number }[] {
  if (text.length < BULK_TEXT) return [{ text, lines: 0 }];
  const lines = text.split("\n");
  const blocks: { text: string; lines: number }[] = [];
  for (let from = 0; from < lines.length; from += CHUNK_LINES) {
    const part = lines.slice(from, from + CHUNK_LINES);
    const end = from + part.length < lines.length ? "\n" : "";
    blocks.push({ text: part.join("\n") + end, lines: part.length });
  }
  return blocks;
}

/** Chips become their literal text: a message being edited keeps its attachments, not live chips. */
function withoutChips(doc: Node): Node {
  const chips: { pos: number; node: Node }[] = [];
  doc.descendants((node, pos) => {
    if (node.type.name === "mention") chips.push({ pos, node });
  });
  const tr = new Transform(doc);
  for (const { pos, node } of chips.reverse()) {
    tr.replaceWith(pos, pos + 1, doc.type.schema.text(`@${node.attrs.path}`, node.marks));
  }
  return tr.doc;
}

/** The editing document for a draft, a history entry or a message opened for editing. */
export function promptDoc(snapshot: PromptSnapshot): Node {
  const schema = promptSchema();
  const own = readDoc(snapshot.doc, snapshot.text);
  if (own) return own;
  const recalled = readDoc(recallFormatted(snapshot.text), snapshot.text);
  if (recalled) {
    const doc = snapshot.mentions.length ? recalled : withoutChips(recalled);
    if (promptMarkdown(doc).mentions.length === snapshot.mentions.length) return doc;
  }
  return Node.fromJSON(schema, promptContent(snapshot.text, snapshot.mentions));
}
