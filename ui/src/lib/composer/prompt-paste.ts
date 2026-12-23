import { closeHistory } from "@tiptap/pm/history";
import { Fragment, type MarkType, Node, Slice } from "@tiptap/pm/model";
import type { EditorView } from "@tiptap/pm/view";
import { PROMPT_CLIPBOARD_TYPE } from "./clipboard-type";
import { pastedImageMentions } from "./images";
import { readPromptClipboard } from "./prompt-clipboard";
import { type MentionSpan, promptContent } from "./prompt-document";
import { type PastedHtml, readHtml } from "./prompt-html";
import { PASTED } from "./prompt-links";
import { promptMarkdown } from "./prompt-markdown";
import type { Attachment } from "./types";

/** One paste is one undo step, whatever was typed just before or after it. */
function commit(view: EditorView, slice: Slice): void {
  const tr = closeHistory(view.state.tr).replaceSelection(slice).setMeta(PASTED, true);
  view.dispatch(tr.scrollIntoView());
  view.dispatch(closeHistory(view.state.tr));
}

/** Code blocks and table cells take characters only. */
function takesBlocks(view: EditorView): boolean {
  const { parent } = view.state.selection.$from;
  return !parent.type.spec.code && parent.type.name !== "tableCell";
}

export function insertPlain(view: EditorView, raw: string): void {
  const text = raw.replaceAll("\r\n", "\n").replaceAll("\r", "\n");
  if (!text) return;
  const { schema, selection, storedMarks } = view.state;
  if (!text.includes("\n") || !takesBlocks(view)) {
    const marks = (schema.marks.dictated as MarkType).removeFromSet(
      storedMarks ?? selection.$from.marks(),
    );
    const literal = selection.$from.parent.type.spec.code ? [] : marks;
    commit(view, new Slice(Fragment.from(schema.text(text, literal)), 0, 0));
    return;
  }
  const blocks = (promptContent(text).content ?? []).map((json) => Node.fromJSON(schema, json));
  commit(view, new Slice(Fragment.from(blocks), 1, 1));
}

function insertRich(view: EditorView, html: PastedHtml): boolean {
  const { schema } = view.state;
  let blocks: Node[];
  try {
    blocks = (html.blocks ?? []).map((json) => Node.fromJSON(schema, json));
    for (const block of blocks) block.check();
  } catch {
    return false;
  }
  if (!takesBlocks(view)) {
    insertPlain(view, promptMarkdown(schema.topNodeType.create(null, blocks)).text);
    return true;
  }
  const open = (node: Node | undefined) => (node?.type.name === "paragraph" ? 1 : 0);
  commit(view, new Slice(Fragment.from(blocks), open(blocks[0]), open(blocks.at(-1))));
  return true;
}

/** The composer's own copy comes back exactly, with chips relabelled for the draft it lands in. */
function insertOwn(
  view: EditorView,
  data: DataTransfer,
  attachments: readonly Attachment[],
): boolean {
  const raw = data.getData(PROMPT_CLIPBOARD_TYPE);
  if (!raw) return false;
  const saved = readPromptClipboard(view.state.schema, raw, data.getData("text/plain"));
  if (!saved) return false;
  if (!takesBlocks(view)) {
    insertPlain(view, data.getData("text/plain"));
    return true;
  }
  const { from, to } = view.state.selection;
  const kept: MentionSpan[] = [];
  view.state.doc.descendants((node, pos) => {
    if (node.type.name !== "mention" || (pos >= from && pos < to)) return;
    const { path, kind, label } = node.attrs;
    kept.push({ start: 0, end: 0, path, kind, label: label ?? undefined });
  });
  const relabelled = pastedImageMentions(saved.mentions, kept, attachments);
  let next = 0;
  let line = kept.some((mention) => mention.kind === "line");
  const rebuild = (fragment: Fragment): Fragment => {
    const nodes: Node[] = [];
    fragment.forEach((node) => {
      if (node.type.name !== "mention") {
        nodes.push(node.isText ? node : node.copy(rebuild(node.content)));
        return;
      }
      const mention = relabelled[next];
      next += 1;
      // A message goes to one line, so a second line chip is dropped.
      if (node.attrs.kind === "line" && line) return;
      line ||= node.attrs.kind === "line";
      const attrs = { ...node.attrs, label: mention?.label ?? node.attrs.label };
      nodes.push(node.type.create(attrs, null, node.marks));
    });
    return Fragment.from(nodes);
  };
  const { content, openStart, openEnd } = saved.slice;
  commit(view, new Slice(rebuild(content), openStart, openEnd));
  return true;
}

/**
 * Puts the clipboard into the document. Returns false when what it carries is a file, which the
 * composer attaches instead.
 */
export function pastePrompt(
  view: EditorView,
  data: DataTransfer,
  options: { plain: boolean; attachments: readonly Attachment[] },
): boolean {
  const hasFiles =
    data.files.length > 0 || [...data.items].some((item) => item.type.startsWith("image/"));
  const text = data.getData("text/plain");
  if (!options.plain && insertOwn(view, data, options.attachments)) return true;
  // VS Code marks its copies; its coloured spans say nothing the plain text does not.
  const source = data.types.includes("vscode-editor-data") ? "" : data.getData("text/html");
  const html = source && !options.plain ? readHtml(source) : null;
  // A spreadsheet adds a picture of the cells next to them; a screenshot has no words of its own.
  if (hasFiles && !html?.hasText && !(options.plain && text)) return false;
  if (html?.blocks && insertRich(view, html)) return true;
  insertPlain(view, text);
  return true;
}
