import type { JSONContent } from "@tiptap/core";
import { type DefaultTreeAdapterTypes, parse } from "parse5";
import { parseStyleSheet, type Rule } from "./prompt-css";
import { codeBlock, type ListEntry, listItems, listNodes, tableNode } from "./prompt-html-blocks";
import {
  attribute,
  classes,
  declarations,
  element,
  find,
  type HtmlElement,
  type HtmlNode,
  type Look,
  lookOf,
  PLAIN,
} from "./prompt-html-tree";
import { safeHref } from "./prompt-schema";

export interface Block {
  node: JSONContent;
  /** A paragraph the source set apart with a margin. */
  spaced?: boolean;
  /** An empty line the source itself had. */
  blank?: boolean;
}

export interface Inline {
  text: string;
  marks: NonNullable<JSONContent["marks"]>;
}

const SKIPPED = new Set(
  "script style head meta title template noscript iframe object embed svg button img input select".split(
    " ",
  ),
);
const BLOCKS = new Set(
  "address article aside center dd details dialog div dl dt fieldset figcaption figure footer form header li main nav p section summary tbody tr".split(
    " ",
  ),
);
const HEADING = ["h1", "h2", "h3", "h4", "h5", "h6"];

function marksOf(look: Look): Inline["marks"] {
  const marks: Inline["marks"] = [];
  if (look.href) marks.push({ type: "link", attrs: { href: look.href } });
  if (look.bold) marks.push({ type: "bold" });
  if (look.italic) marks.push({ type: "italic" });
  if (look.strike) marks.push({ type: "strike" });
  if (look.mono) marks.push({ type: "code" });
  return marks;
}

/** Inline runs as text nodes: line ends trimmed, neighbours with the same marks merged. */
export function textNodes(runs: readonly Inline[]): JSONContent[] {
  const lines: Inline[][] = [[]];
  for (const run of runs) {
    run.text.split("\n").forEach((part, index) => {
      if (index) lines.push([]);
      if (part) lines.at(-1)?.push({ text: part, marks: run.marks });
    });
  }
  const result: Inline[] = [];
  lines.forEach((line, index) => {
    const first = line[0];
    if (first && !first.marks.some((mark) => mark.type === "code"))
      first.text = first.text.trimStart();
    const last = line.at(-1);
    if (last && !last.marks.some((mark) => mark.type === "code")) last.text = last.text.trimEnd();
    if (index) result.push({ text: "\n", marks: [] });
    result.push(...line.filter((run) => run.text));
  });
  while (result[0]?.text === "\n") result.shift();
  while (result.at(-1)?.text === "\n") result.pop();
  const merged: Inline[] = [];
  for (const run of result) {
    const previous = merged.at(-1);
    if (previous && JSON.stringify(previous.marks) === JSON.stringify(run.marks)) {
      previous.text += run.text;
    } else merged.push({ ...run });
  }
  return merged.map(({ text, marks }) => ({
    type: "text",
    text,
    ...(marks.length ? { marks } : {}),
  }));
}

/** Collects the blocks of one container: the document, a quote, a list item or a table cell. */
export class Flow {
  readonly blocks: Block[] = [];
  #runs: Inline[] = [];

  constructor(readonly rules: readonly Rule[]) {}

  flush(spaced = false): boolean {
    const runs = this.#runs;
    this.#runs = [];
    const content = textNodes(runs);
    if (content.length) this.blocks.push({ node: { type: "paragraph", content }, spaced });
    return content.length > 0;
  }

  push(node: JSONContent): void {
    this.flush();
    this.blocks.push({ node });
  }

  blank(): void {
    this.blocks.push({ node: { type: "paragraph" }, blank: true });
  }

  walk(nodes: readonly HtmlNode[], look: Look): void {
    for (let index = 0; index < nodes.length; index += 1) {
      const node = nodes[index] as HtmlNode;
      if (node.nodeName === "#text") {
        this.#text("value" in node ? String(node.value) : "", look);
        continue;
      }
      const self = element(node);
      if (!self) continue;
      const entries: ListEntry[] = [];
      let next = index;
      // Neighbouring lists are one list: Google Docs and Word put nested levels side by side.
      for (let at = index; at < nodes.length; at += 1) {
        const sibling = nodes[at] as HtmlNode;
        const list = element(sibling);
        if (list) {
          const found = listItems(list, look, this.rules);
          if (!found) break;
          entries.push(...found);
          next = at;
        } else if ("value" in sibling && String(sibling.value).trim()) break;
      }
      if (entries.length) {
        this.flush();
        for (const list of listNodes(entries)) this.push(list);
        index = next;
        continue;
      }
      this.#element(self, look);
    }
  }

  #text(value: string, look: Look): void {
    let text = value.replaceAll("\u00a0", " ").replaceAll("\r", "");
    if (!look.pre) {
      text = text.replace(/[\t\n ]+/g, " ");
      const previous = this.#runs.at(-1)?.text;
      if (
        text.startsWith(" ") &&
        (!previous || previous.endsWith(" ") || previous.endsWith("\n"))
      ) {
        text = text.slice(1);
      }
    }
    if (text) this.#runs.push({ text, marks: marksOf(look) });
  }

  #element(self: HtmlElement, parent: Look): void {
    const tag = self.tagName;
    if (SKIPPED.has(tag)) return;
    const style = declarations(self, this.rules);
    if (style.display === "none" || style["mso-list"] === "ignore") return;
    const look = lookOf(parent, tag, style);
    if (tag === "a") look.href = safeHref(attribute(self, "href"));
    if (tag === "br") {
      if (classes(self).includes("apple-interchange-newline")) return;
      if (this.#runs.length) this.#runs.push({ text: "\n", marks: [] });
      else this.blank();
      return;
    }
    if (tag === "hr") {
      this.push({ type: "paragraph", content: [{ type: "text", text: "---" }] });
      return;
    }
    if (tag === "pre") {
      this.flush();
      const block = codeBlock(self, this.blocks.at(-1)?.node);
      if (block.replacesLabel) this.blocks.pop();
      this.push(block.node);
      return;
    }
    if (tag === "table") {
      this.flush();
      for (const node of tableNode(self, look, this.rules)) this.push(node);
      return;
    }
    if (tag === "blockquote") {
      this.flush();
      const inner = new Flow(this.rules);
      inner.walk(self.childNodes, look);
      const content = inner.result();
      if (content.length) this.push({ type: "blockquote", content });
      return;
    }
    const level = HEADING.indexOf(tag) + 1;
    if (level) {
      this.flush();
      const inner = new Flow(this.rules);
      inner.walk(self.childNodes, { ...look, bold: false });
      const content = textNodes(
        inner.#all().map((node) => ({
          text: String(node.text).replaceAll("\n", " "),
          marks: (node.marks ?? []).filter((mark) => mark.type !== "bold"),
        })),
      );
      if (content.length) this.push({ type: "heading", attrs: { level }, content });
      return;
    }
    if (!BLOCKS.has(tag)) {
      this.walk(self.childNodes, look);
      return;
    }
    this.flush();
    const before = this.blocks.length;
    this.walk(self.childNodes, look);
    // The shorthand is top, right, bottom: a missing bottom repeats the top.
    const short = style.margin?.split(" ");
    const margins = [
      style["margin-top"] ?? short?.[0],
      style["margin-bottom"] ?? short?.[2] ?? short?.[0],
    ];
    const spaced = tag === "p" && !margins.every((value) => value?.startsWith("0"));
    this.flush(spaced);
    // `<p>&nbsp;</p>` and `<p><br></p>` are the source's own empty line.
    if (tag === "p" && this.blocks.length === before) this.blank();
  }

  #all(): JSONContent[] {
    this.flush();
    return this.blocks.flatMap((block) => block.node.content ?? []);
  }

  /** The blocks in order, with an empty line wherever Markdown needs or the source showed one. */
  result(): JSONContent[] {
    this.flush();
    const out: Block[] = [];
    for (const block of this.blocks) {
      const previous = out.at(-1);
      if (block.blank && (!previous || previous.blank)) continue;
      if (previous && !previous.blank && !block.blank && separated(previous, block)) {
        out.push({ node: { type: "paragraph" }, blank: true });
      }
      out.push(block);
    }
    while (out.at(-1)?.blank) out.pop();
    return out.map((block) => block.node);
  }
}

function separated(above: Block, below: Block): boolean {
  if (above.spaced || below.spaced) return true;
  const a = above.node.type;
  const b = below.node.type;
  const alone = ["heading", "table", "codeBlock"];
  if (alone.includes(a ?? "") || alone.includes(b ?? "")) return true;
  // A line right under a list or quote would be read as part of it.
  return b === "paragraph" && a !== "paragraph";
}

export interface PastedHtml {
  /** The document's blocks, or null when it says nothing the plain text does not. */
  blocks: JSONContent[] | null;
  hasText: boolean;
  hasTable: boolean;
}

const STRUCTURE = new Set([
  "heading",
  "codeBlock",
  "blockquote",
  "bulletList",
  "orderedList",
  "table",
]);

function structured(node: JSONContent): boolean {
  if (STRUCTURE.has(node.type ?? "") || node.marks?.length) return true;
  return node.content?.some(structured) ?? false;
}

function contains(node: JSONContent, type: string): boolean {
  return node.type === type || (node.content?.some((child) => contains(child, type)) ?? false);
}

/** A code editor wraps everything in one monospaced, preformatted element of coloured spans. */
function fromCodeEditor(body: HtmlElement, rules: readonly Rule[]): boolean {
  const children = body.childNodes.filter(
    (node) => element(node) || ("value" in node && String(node.value).trim()),
  );
  const only = children.length === 1 ? element(children[0] as HtmlNode) : null;
  if (!only || only.tagName === "pre") return false;
  const look = lookOf(PLAIN, only.tagName, declarations(only, rules));
  return look.mono && look.pre;
}

/**
 * Reads copied HTML into the composer's schema and nothing else. parse5 builds a tree without a
 * document, so nothing in it can run or load.
 */
export function readHtml(html: string): PastedHtml {
  const document: DefaultTreeAdapterTypes.Document = parse(html);
  const root = document.childNodes.map(element).find(Boolean);
  const body = root && find(root, (child) => child.tagName === "body");
  if (!root || !body) return { blocks: null, hasText: false, hasTable: false };
  const rules: Rule[] = [];
  const collect = (node: HtmlElement) => {
    if (node.tagName === "style") {
      const css = node.childNodes.map((child) => ("value" in child ? String(child.value) : ""));
      rules.push(...parseStyleSheet(css.join("")));
    }
    for (const child of node.childNodes) {
      const next = element(child);
      if (next) collect(next);
    }
  };
  collect(root);
  const flow = new Flow(rules);
  flow.walk(body.childNodes, lookOf(PLAIN, "body", declarations(body, rules)));
  const blocks = flow.result();
  const doc = { type: "doc", content: blocks };
  const hasText = contains(doc, "text");
  const onlyPre =
    blocks.length === 1 && blocks[0]?.type === "codeBlock" && !blocks[0].attrs?.language;
  const keep = hasText && !onlyPre && !fromCodeEditor(body, rules) && blocks.some(structured);
  return { blocks: keep ? blocks : null, hasText, hasTable: keep && contains(doc, "table") };
}
