import type { Mark, Node } from "@tiptap/pm/model";
import type { MentionSpan } from "./prompt-document";

/** One serialised piece of the document. Mention offsets are relative to its text. */
export interface Markdown {
  text: string;
  mentions: MentionSpan[];
  /** Characters of the document's own text, and how many of them voice input wrote. */
  chars: number;
  dictated: number;
  formatted: boolean;
}

function piece(text: string): Markdown {
  return { text, mentions: [], chars: 0, dictated: 0, formatted: false };
}

function join(parts: readonly Markdown[], separator: string): Markdown {
  const out = piece("");
  const texts: string[] = [];
  let offset = 0;
  for (const part of parts) {
    for (const mention of part.mentions) {
      out.mentions.push({ ...mention, start: mention.start + offset, end: mention.end + offset });
    }
    texts.push(part.text);
    offset += part.text.length + separator.length;
    out.chars += part.chars;
    out.dictated += part.dictated;
    out.formatted ||= part.formatted;
  }
  out.text = texts.join(separator);
  return out;
}

/** Replaces every `from` and keeps the mention offsets pointing at the same mentions. */
function substitute(part: Markdown, from: string, to: string): Markdown {
  const pieces = part.text.split(from);
  if (pieces.length === 1) return part;
  const found: number[] = [];
  let at = 0;
  for (const chunk of pieces.slice(0, -1)) {
    at += chunk.length;
    found.push(at);
    at += from.length;
  }
  const shift = (offset: number) =>
    offset + found.filter((index) => index < offset).length * (to.length - from.length);
  return {
    ...part,
    text: pieces.join(to),
    mentions: part.mentions.map((m) => ({ ...m, start: shift(m.start), end: shift(m.end) })),
  };
}

function prefixed(part: Markdown, first: string, rest: string): Markdown {
  return join([piece(first), substitute(part, "\n", `\n${rest}`)], "");
}

const PRIORITY = ["link", "strike", "bold", "italic", "code"];
const EMPHASIS = new Set(["strike", "bold", "italic"]);

interface Run {
  text: string;
  marks: readonly Mark[];
  mention?: MentionSpan;
}

/** A code span needs a fence longer than any run of backticks inside it. */
function fence(text: string, minimum: number): string {
  let longest = 0;
  let run = 0;
  for (const char of text) {
    run = char === "`" ? run + 1 : 0;
    if (run > longest) longest = run;
  }
  return "`".repeat(Math.max(minimum, longest + 1));
}

function escapeHref(href: string): string {
  return href.replaceAll(" ", "%20").replaceAll("(", "%28").replaceAll(")", "%29");
}

function open(mark: Mark, run: string): string {
  switch (mark.type.name) {
    case "bold":
      return "**";
    case "italic":
      return "*";
    case "strike":
      return "~~";
    case "link":
      return mark.attrs.href === run ? "" : "[";
    case "code": {
      const ticks = fence(run, 1);
      return run.startsWith("`") ? `${ticks} ` : ticks;
    }
    default:
      return "";
  }
}

function close(mark: Mark, run: string): string {
  switch (mark.type.name) {
    case "link":
      return mark.attrs.href === run ? "" : `](${escapeHref(String(mark.attrs.href))})`;
    case "code": {
      const ticks = fence(run, 1);
      return run.endsWith("`") ? ` ${ticks}` : ticks;
    }
    default:
      return open(mark, run);
  }
}

/** The text a mark covers from this run on. */
function extent(runs: readonly Run[], from: number, mark: Mark): string {
  let text = "";
  for (let index = from; index < runs.length; index += 1) {
    const run = runs[index];
    if (!run?.marks.some((other) => other.eq(mark))) break;
    text += run.text;
  }
  return text;
}

/** Markdown emphasis cannot start or end with a space, so a space at its edge stays outside it. */
function trimEmphasis(runs: Run[]): Run[] {
  const split: Run[] = [];
  for (const run of runs) {
    if (run.mention || !run.marks.some((mark) => EMPHASIS.has(mark.type.name))) {
      split.push(run);
      continue;
    }
    const core = run.text.trim();
    const lead = core ? run.text.indexOf(core) : run.text.length;
    for (const text of [run.text.slice(0, lead), core, run.text.slice(lead + core.length)]) {
      if (text) split.push({ text, marks: run.marks });
    }
  }
  const solid = (index: number, step: number): Run | undefined => {
    for (let at = index + step; at >= 0 && at < split.length; at += step) {
      if (split[at]?.text.trim()) return split[at];
    }
    return undefined;
  };
  return split.map((run, index) => {
    if (run.mention || run.text.trim()) return run;
    const before = solid(index, -1);
    const after = solid(index, 1);
    const marks = run.marks.filter(
      (mark) =>
        !EMPHASIS.has(mark.type.name) ||
        (before?.marks.some((other) => other.eq(mark)) &&
          after?.marks.some((other) => other.eq(mark))),
    );
    return { ...run, marks };
  });
}

/** One line of inline content. Delimiters open and close as a stack, the longest mark outermost. */
function line(runs: Run[]): Markdown {
  const items = trimEmphasis(runs);
  const out = piece("");
  let text = "";
  const stack: { mark: Mark; run: string }[] = [];
  const closeFrom = (depth: number) => {
    while (stack.length > depth) {
      const top = stack.pop();
      if (top) text += close(top.mark, top.run);
    }
  };
  items.forEach((item, index) => {
    const marks = item.marks.filter((mark) => PRIORITY.includes(mark.type.name));
    let keep = 0;
    while (keep < stack.length && marks.some((mark) => mark.eq(stack[keep]?.mark as Mark)))
      keep += 1;
    closeFrom(keep);
    const opening = marks
      .filter((mark) => !stack.some((entry) => entry.mark.eq(mark)))
      .map((mark) => ({ mark, run: extent(items, index, mark) }))
      .sort(
        (a, b) =>
          Number(a.mark.type.name === "code") - Number(b.mark.type.name === "code") ||
          b.run.length - a.run.length ||
          PRIORITY.indexOf(a.mark.type.name) - PRIORITY.indexOf(b.mark.type.name),
      );
    for (const entry of opening) {
      text += open(entry.mark, entry.run);
      stack.push(entry);
    }
    if (item.mention) {
      out.mentions.push({
        ...item.mention,
        start: text.length,
        end: text.length + item.text.length,
      });
    }
    text += item.text;
  });
  closeFrom(0);
  out.text = text;
  return out;
}

function inline(node: Node): Markdown {
  const lines: Run[][] = [[]];
  let chars = 0;
  let dictated = 0;
  let formatted = false;
  node.forEach((child) => {
    if (child.type.name === "mention") {
      const path = String(child.attrs.path);
      const mention: MentionSpan = {
        start: 0,
        end: 0,
        path,
        kind: child.attrs.kind,
        ...(child.attrs.context ? { context: child.attrs.context } : {}),
        ...(child.attrs.label ? { label: String(child.attrs.label) } : {}),
      };
      lines.at(-1)?.push({ text: `@${path}`, marks: child.marks, mention });
      return;
    }
    if (child.type.name === "address") {
      lines.at(-1)?.push({ text: String(child.attrs.href), marks: child.marks });
      formatted ||= child.marks.some((mark) => mark.type.name !== "dictated");
      return;
    }
    const text = child.text ?? "";
    chars += text.length;
    for (const mark of child.marks) {
      if (mark.type.name === "dictated") dictated += text.length;
      else formatted = true;
    }
    text.split("\n").forEach((part, index) => {
      if (index) lines.push([]);
      if (part) lines.at(-1)?.push({ text: part, marks: child.marks });
    });
  });
  // Plain text skips the delimiter walk: it is most of every document and all of a large paste.
  const out = formatted
    ? join(lines.map(line), "\n")
    : join(
        lines.map((runs) => {
          const out = piece("");
          for (const run of runs) {
            if (run.mention) {
              out.mentions.push({
                ...run.mention,
                start: out.text.length,
                end: out.text.length + run.text.length,
              });
            }
            out.text += run.text;
          }
          return out;
        }),
        "\n",
      );
  return { ...out, chars, dictated, formatted };
}

function table(node: Node): Markdown {
  const rows: Markdown[][] = [];
  node.forEach((row) => {
    const cells: Markdown[] = [];
    row.forEach((cell) => {
      cells.push(substitute(substitute(inline(cell), "|", "\\|"), "\n", "<br>"));
    });
    rows.push(cells);
  });
  const width = Math.max(...rows.map((cells) => cells.length));
  const lines = rows.map((cells) => {
    const padded = [...cells];
    while (padded.length < width) padded.push(piece(""));
    return join([piece("| "), join(padded, " | "), piece(" |")], "");
  });
  lines.splice(1, 0, piece(`|${" --- |".repeat(width)}`));
  return join(lines, "\n");
}

function list(node: Node, ordered: boolean): Markdown {
  const items: Markdown[] = [];
  node.forEach((item, _offset, index) => {
    const number = ordered ? `${Number(node.attrs.start) + index}. ` : "- ";
    const checked = item.attrs.checked;
    const box = checked === null ? "" : checked ? "[x] " : "[ ] ";
    const inner = blocks(item);
    // The box is part of the first line, but continuation lines align with the marker.
    items.push(prefixed(inner, number + box, " ".repeat(number.length)));
  });
  return join(items, "\n");
}

function render(node: Node): Markdown {
  switch (node.type.name) {
    case "paragraph":
      return inline(node);
    case "heading": {
      const content = substitute(inline(node), "\n", " ");
      return prefixed(content, `${"#".repeat(Number(node.attrs.level))} `, "");
    }
    case "codeBlock": {
      const code = node.textContent;
      const ticks = fence(code, 3);
      return {
        ...piece(`${ticks}${node.attrs.language}\n${code}\n${ticks}`),
        chars: code.length,
      };
    }
    case "blockquote":
      return prefixed(blocks(node), "> ", "> ");
    case "bulletList":
      return list(node, false);
    case "orderedList":
      return list(node, true);
    case "table":
      return table(node);
    default:
      return blocks(node);
  }
}

// ProseMirror nodes are immutable and unchanged ones are shared, so a keystroke serialises one block.
const cache = new WeakMap<Node, Markdown>();

function block(node: Node): Markdown {
  let result = cache.get(node);
  if (!result) {
    result = render(node);
    if (node.type.name !== "paragraph") result.formatted = true;
    cache.set(node, result);
  }
  return result;
}

function blocks(parent: Node): Markdown {
  const parts: Markdown[] = [];
  parent.forEach((child) => {
    parts.push(block(child));
  });
  return join(parts, "\n");
}

/**
 * The document as the Markdown that is sent and stored. Blocks are one line break apart, so what the
 * composer shows as a blank line is exactly one.
 */
export function promptMarkdown(doc: Node): Markdown {
  const parts: Markdown[] = [];
  doc.forEach((child) => {
    parts.push(block(child));
  });
  // The empty line kept after a table or code block so there is somewhere to type is not content.
  const last = doc.lastChild;
  if (
    doc.childCount > 1 &&
    last?.type.name === "paragraph" &&
    !last.childCount &&
    doc.child(doc.childCount - 2).type.name !== "paragraph"
  ) {
    parts.pop();
  }
  return join(parts, "\n");
}

export function voiceShare(markdown: Pick<Markdown, "chars" | "dictated">): number {
  return markdown.chars ? Math.round((100 * markdown.dictated) / markdown.chars) : 0;
}
