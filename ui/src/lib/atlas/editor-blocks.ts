// Pure text operations on the Markdown document: line prefixes, blocks, turning into. No DOM.
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import type { ChangeSet, ChangeSpec, EditorState, Line } from "@codemirror/state";
import { newline } from "./frontmatter";

/** CM indexes line breaks as one character. Splice into the original bytes outside changed ranges. */
export function patch(raw: string, changes: ChangeSet) {
  const eol = newline(raw);
  const starts = [0];
  for (let i = 0; i < raw.length; i++) if (raw[i] === "\n") starts.push(i + 1);
  const offsets: number[] = [];
  let offset = 0;
  for (const start of starts) {
    if (start > 1 && raw[start - 2] === "\r") offset++;
    offsets.push(offset);
  }
  const index = (pos: number) => {
    let line = 0;
    while (line + 1 < starts.length && (starts[line + 1] ?? 0) - (offsets[line + 1] ?? 0) <= pos)
      line++;
    return pos + (offsets[line] ?? 0);
  };
  let result = "",
    last = 0;
  changes.iterChanges((from, to, _a, _b, inserted) => {
    result += raw.slice(last, index(from)) + inserted.sliceString(0, inserted.length, eol);
    last = index(to);
  });
  return result + raw.slice(last);
}

export const treeOf = (state: EditorState) =>
  ensureSyntaxTree(state, state.doc.length, 100) ?? syntaxTree(state);

/** Names of the syntax nodes around a position, innermost first. */
export function around(state: EditorState, pos: number, side: -1 | 1 = 1) {
  const names: string[] = [];
  for (let n = treeOf(state).resolveInner(pos, side); n.parent; n = n.parent) names.push(n.name);
  return names;
}
export const inCode = (state: EditorState, pos: number) =>
  around(state, pos, -1).some((n) => n === "FencedCode" || n === "CodeBlock");

export type Kind =
  | "text"
  | "h1"
  | "h2"
  | "h3"
  | "todo"
  | "bullet"
  | "number"
  | "quote"
  | "h4"
  | "h5"
  | "h6";
export interface Prefix {
  /** Where the content starts: everything before it is hidden and the caret cannot enter it. */
  end: number;
  kind: Kind;
  /** Leading whitespace of the line. */
  indent: string;
  /** Number of list items around the line, 0 outside lists. */
  depth: number;
  markFrom: number;
  checked: boolean;
}

const space = (c: string | undefined) => c === " " || c === "\t";

export function linePrefix(state: EditorState, line: Line): Prefix {
  const { text } = line;
  let indent = 0;
  while (space(text[indent])) indent++;
  const prefix: Prefix = {
    end: line.from,
    kind: "text",
    indent: text.slice(0, indent),
    depth: 0,
    markFrom: line.from + indent,
    checked: false,
  };
  const tree = syntaxTree(state);
  tree.iterate({
    from: line.from,
    to: line.to,
    enter(node) {
      const { name, from, to } = node;
      const mark = name === "ListMark" || name === "QuoteMark" || name === "HeaderMark";
      if (!mark && name !== "TaskMarker") return;
      if (from < line.from || text.slice(prefix.end - line.from, from - line.from).trim()) return;
      if (name === "HeaderMark" && !node.node.parent?.name.startsWith("ATX")) return;
      const after = text[to - line.from];
      // "-", "#" or "1." alone is not a prefix yet: it converts when the space is typed.
      if (!space(after) && !(name === "QuoteMark" && after !== undefined)) return;
      if (prefix.end === line.from) prefix.markFrom = from;
      prefix.end = space(after) ? to + 1 : to;
      if (name === "HeaderMark") prefix.kind = `h${to - from}` as Kind;
      else if (name === "QuoteMark") prefix.kind = "quote";
      else if (name === "TaskMarker") {
        prefix.kind = "todo";
        prefix.checked = text[from - line.from + 1] !== " ";
      } else prefix.kind = isDigit(text[from - line.from]) ? "number" : "bullet";
    },
  });
  if (indent || prefix.end > line.from) {
    let node = tree.resolveInner(line.from + indent, 1);
    let code = false;
    for (; node.parent; node = node.parent) {
      if (node.name === "ListItem") prefix.depth++;
      if (node.name === "FencedCode" || node.name === "CodeBlock") code = true;
    }
    // A continuation line of a list item hides its indentation too.
    if (prefix.end === line.from && prefix.depth && !code) prefix.end = line.from + indent;
  }
  return prefix;
}
function isDigit(c: string | undefined) {
  return !!c && c >= "0" && c <= "9";
}

export interface Block {
  from: number;
  to: number;
  name: string;
  list: boolean;
  /** The number of an ordered list item, so moving items keeps the numbering. */
  number?: string;
}

/** Top-level blocks in order. Each item of a top-level list is its own block. */
export function blocks(state: EditorState): Block[] {
  const result: Block[] = [];
  const { doc } = state;
  const add = (from: number, to: number, name: string, list: boolean) => {
    const first = doc.lineAt(from);
    let last = doc.lineAt(to);
    while (last.number > first.number && !last.text.trim()) last = doc.line(last.number - 1);
    const block: Block = { from: first.from, to: last.to, name, list };
    if (list) {
      let digits = "";
      for (let i = first.text.length - first.text.trimStart().length; i < first.text.length; i++) {
        if (!isDigit(first.text[i])) break;
        digits += first.text[i];
      }
      if (digits) block.number = digits;
    }
    result.push(block);
  };
  for (let node = treeOf(state).topNode.firstChild; node; node = node.nextSibling) {
    if (node.name === "BulletList" || node.name === "OrderedList")
      for (let item = node.firstChild; item; item = item.nextSibling)
        add(item.from, item.to, item.name, true);
    else add(node.from, node.to, node.name, false);
  }
  return result;
}

/** The block at a position; an empty line outside every block is a block of its own. */
export function blockAt(state: EditorState, pos: number): Block {
  const line = state.doc.lineAt(pos);
  return (
    blocks(state).find((b) => b.from <= line.to && b.to >= line.from) ?? {
      from: line.from,
      to: line.to,
      name: "Empty",
      list: false,
    }
  );
}

interface Edit {
  changes: ChangeSpec;
  anchor: number;
}

/** Smallest change that turns the old text of a range into the new one. */
export function replaceRange(state: EditorState, from: number, to: number, insert: string) {
  const old = state.doc.sliceString(from, to);
  let start = 0;
  while (start < old.length && start < insert.length && old[start] === insert[start]) start++;
  let end = 0;
  while (
    end < old.length - start &&
    end < insert.length - start &&
    old[old.length - 1 - end] === insert[insert.length - 1 - end]
  )
    end++;
  return { from: from + start, to: to - end, insert: insert.slice(start, insert.length - end) };
}

/** Moves block `index` so that it lands before block `to` (`blocks.length` means the end). */
export function moveBlock(state: EditorState, index: number, to: number): Edit | undefined {
  const list = blocks(state);
  const moved = list[index];
  if (!moved || to < 0 || to > list.length || to === index || to === index + 1) return;
  const order = list.map((_, i) => i);
  order.splice(index, 1);
  order.splice(to > index ? to - 1 : to, 0, index);
  // One block either side: the separators next to the moved text may have to change.
  const low = Math.max(0, Math.min(index, to) - 1);
  const high = Math.min(list.length - 1, Math.max(index, to - 1) + 1);
  const { doc } = state;
  let out = "";
  let anchor = 0;
  for (let slot = low; slot <= high; slot++) {
    const here = list[slot] as Block;
    const block = list[order[slot] as number] as Block;
    let text = doc.sliceString(block.from, block.to);
    // Ordered items keep the number of the place they take.
    if (here.number && block.number) {
      const at = text.indexOf(block.number);
      text = text.slice(0, at) + here.number + text.slice(at + block.number.length);
    }
    if (order[slot] === index) anchor = here.from === list[low]?.from ? 0 : out.length;
    out += text;
    if (slot === high) continue;
    let gap = doc.sliceString(here.to, (list[slot + 1] as Block).from);
    const next = list[order[slot + 1] as number] as Block;
    const items = block.list && next.list;
    // Items moved next to each other close up, unless the list was already loose there.
    if (items && !(here.list && (list[slot + 1] as Block).list)) gap = "\n";
    // A single newline only separates list items and headings; other text would merge.
    else if (gap === "\n" && !items && !block.name.startsWith("ATX")) gap = "\n\n";
    out += gap;
  }
  const from = (list[low] as Block).from;
  return {
    changes: replaceRange(state, from, (list[high] as Block).to, out),
    anchor: from + anchor,
  };
}

export function duplicateBlock(state: EditorState, block: Block): Edit {
  const gap = block.list ? "\n" : "\n\n";
  const text = state.doc.sliceString(block.from, block.to);
  return { changes: { from: block.to, insert: gap + text }, anchor: block.to + gap.length };
}

export function removeBlock(state: EditorState, block: Block): Edit {
  const list = blocks(state);
  const next = list.find((b) => b.from > block.to);
  const previous = list.findLast((b) => b.to < block.from);
  const from = next || !previous ? block.from : previous.to;
  return {
    changes: { from, to: next ? next.from : previous ? block.to : state.doc.length },
    anchor: from,
  };
}

const prefixes: Record<Kind, string> = {
  text: "",
  h1: "# ",
  h2: "## ",
  h3: "### ",
  h4: "#### ",
  h5: "##### ",
  h6: "###### ",
  todo: "- [ ] ",
  bullet: "- ",
  number: "1. ",
  quote: "> ",
};

/** Changes the prefix of every line with text between two positions (or of one empty line). */
export function turnInto(state: EditorState, from: number, to: number, kind: Kind): ChangeSpec[] {
  const { doc } = state;
  const first = doc.lineAt(from).number;
  const last = doc.lineAt(to).number;
  const changes: ChangeSpec[] = [];
  let number = 1;
  for (let i = first; i <= last; i++) {
    const line = doc.line(i);
    if (first !== last && !line.text.trim()) continue;
    const names = around(state, line.from + line.text.length - line.text.trimStart().length);
    if (names.some((n) => n === "FencedCode" || n === "CodeBlock" || n === "Table")) continue;
    const old = linePrefix(state, line);
    const listKind = kind === "todo" || kind === "bullet" || kind === "number";
    let insert = kind === "number" ? `${number++}. ` : prefixes[kind];
    if (listKind) insert = old.indent + insert;
    // Text right under a list item or a quote would be read as part of it.
    if (kind === "text" && old.kind !== "text" && i === first && continues(state, line))
      insert = `\n${insert}`;
    // A bare "- " under a paragraph reads as a heading underline, so a list starts a line lower.
    if (listKind && !line.text.trim() && i > 1 && doc.line(i - 1).text.trim())
      if (!around(state, doc.line(i - 1).to, -1).includes("ListItem")) insert = `\n${insert}`;
    const change = replaceRange(state, line.from, Math.max(old.end, line.from), insert);
    if (change.from !== change.to || change.insert) changes.push(change);
  }
  return changes;
}

/** Whether a plain line written here would lazily continue the block above. */
export function continues(state: EditorState, line: Line) {
  if (line.number === 1) return false;
  const above = state.doc.line(line.number - 1);
  if (!above.text.trim()) return false;
  return around(state, above.to, -1).some(
    (n) => n === "ListItem" || n === "Blockquote" || n === "Table",
  );
}
