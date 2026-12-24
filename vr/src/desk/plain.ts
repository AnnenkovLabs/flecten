import type { Nodes } from "mdast";
import { fromMarkdown } from "mdast-util-from-markdown";
import { gfmFromMarkdown } from "mdast-util-gfm";
import { gfm } from "micromark-extension-gfm";

export interface Block {
  text: string;
  code: boolean;
}

function inline(node: Nodes): string {
  if ("value" in node) return node.value;
  if (node.type === "break") return "\n";
  if ("alt" in node) return node.alt ?? "";
  return "children" in node ? node.children.map(inline).join("") : "";
}

function blocks(node: Nodes): Block[] {
  if (node.type === "code") return [{ text: node.value, code: true }];
  if (node.type === "root" || node.type === "blockquote") return node.children.flatMap(blocks);
  if (node.type === "list")
    return node.children.flatMap((item) => {
      const [first, ...others] = item.children.flatMap(blocks);
      return first ? [{ ...first, text: `• ${first.text}` }, ...others] : [];
    });
  const text =
    node.type === "table"
      ? node.children.map((row) => row.children.map(inline).join(" · ")).join("\n")
      : inline(node);
  return text ? [{ text, code: false }] : [];
}

/** Markdown as plain readable paragraphs, with code kept apart. */
export const plain = (markdown: string): Block[] =>
  blocks(fromMarkdown(markdown, { extensions: [gfm()], mdastExtensions: [gfmFromMarkdown()] }));
