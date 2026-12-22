import type { JSONContent } from "@tiptap/core";
import type { Rule } from "./prompt-css";
import { Flow, type Inline, textNodes } from "./prompt-html";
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
  preText,
} from "./prompt-html-tree";

function languageOf(node: HtmlElement): string {
  for (const name of classes(node)) {
    for (const prefix of ["language-", "lang-", "highlight-source-"]) {
      if (name.startsWith(prefix)) return name.slice(prefix.length);
    }
  }
  return attribute(node, "data-language") ?? attribute(node, "lang") ?? "";
}

export function codeBlock(
  pre: HtmlElement,
  previous: JSONContent | undefined,
): { node: JSONContent; replacesLabel: boolean } {
  const code = find(pre, (child) => child.tagName === "code");
  const parent = pre.parentNode && "tagName" in pre.parentNode ? pre.parentNode : null;
  const language =
    (code && languageOf(code)) || languageOf(pre) || (parent ? languageOf(parent) : "");
  let text = preText(code ?? pre)
    .replaceAll("\r", "")
    .replaceAll("\u00a0", " ");
  if (text.endsWith("\n")) text = text.slice(0, -1);
  // Chat apps print the language name above the block; the fence already carries it.
  const label = previous?.content?.map((child) => child.text ?? "").join("");
  return {
    node: {
      type: "codeBlock",
      attrs: { language: language.toLowerCase() },
      ...(text ? { content: [{ type: "text", text }] } : {}),
    },
    replacesLabel: Boolean(language) && label?.toLowerCase() === language.toLowerCase(),
  };
}

export interface ListEntry {
  level: number;
  ordered: boolean;
  start: number;
  checked: boolean | null;
  content: JSONContent[];
}

const isList = (node: HtmlElement) => node.tagName === "ul" || node.tagName === "ol";

function checkbox(item: HtmlElement): boolean | null {
  if (attribute(item, "role") === "checkbox") return attribute(item, "aria-checked") === "true";
  const box = find(
    item,
    (child) => child.tagName === "input" && attribute(child, "type") === "checkbox",
  );
  return box ? attribute(box, "checked") !== undefined : null;
}

function gather(
  list: HtmlElement,
  depth: number,
  look: Look,
  rules: readonly Rule[],
  out: ListEntry[],
): void {
  const ordered = list.tagName === "ol";
  let number = Number(attribute(list, "start") ?? 1) || 1;
  for (const child of list.childNodes) {
    const item = element(child);
    if (!item) continue;
    if (isList(item)) {
      gather(item, depth + 1, look, rules, out);
      continue;
    }
    if (item.tagName !== "li") continue;
    const own = lookOf(look, "li", declarations(item, rules));
    const flow = new Flow(rules);
    flow.walk(
      item.childNodes.filter((node) => {
        const next = element(node);
        return !next || !isList(next);
      }),
      own,
    );
    flow.flush();
    const content = flow.blocks.filter((block) => !block.blank).map((block) => block.node);
    out.push({
      level: Number(attribute(item, "aria-level")) || depth,
      ordered,
      start: number,
      checked: checkbox(item),
      content: content.length ? content : [{ type: "paragraph" }],
    });
    number += 1;
    for (const node of item.childNodes) {
      const nested = element(node);
      if (nested && isList(nested)) gather(nested, depth + 1, look, rules, out);
    }
  }
}

/** Word writes lists as paragraphs that carry their level and a typed-out marker. */
function wordItem(node: HtmlElement, look: Look, rules: readonly Rule[]): ListEntry | null {
  const style = declarations(node, rules);
  const list = style["mso-list"];
  if (!list || list === "none" || list === "ignore") return null;
  const level =
    Number(
      list
        .split(" ")
        .find((part) => part.startsWith("level"))
        ?.slice(5),
    ) || 1;
  const marker = find(node, (child) => declarations(child, rules)["mso-list"] === "ignore");
  const sign = marker ? preText(marker).replaceAll("\u00a0", " ").trim() : "";
  const flow = new Flow(rules);
  flow.walk(node.childNodes, lookOf(look, node.tagName, style));
  flow.flush();
  return {
    level,
    ordered: sign.endsWith(".") || sign.endsWith(")"),
    start: Number.parseInt(sign, 10) || 1,
    checked: null,
    content: flow.blocks.length ? flow.blocks.map((block) => block.node) : [{ type: "paragraph" }],
  };
}

export function listItems(
  node: HtmlElement,
  look: Look,
  rules: readonly Rule[],
): ListEntry[] | null {
  if (isList(node)) {
    const out: ListEntry[] = [];
    gather(node, 1, look, rules, out);
    return out;
  }
  if (node.tagName !== "p") return null;
  const item = wordItem(node, look, rules);
  return item ? [item] : null;
}

/** Builds nested lists from flat entries and their levels. */
export function listNodes(entries: readonly ListEntry[]): JSONContent[] {
  const lists: JSONContent[] = [];
  const open: { level: number; list: JSONContent }[] = [];
  for (const entry of entries) {
    const type = entry.ordered ? "orderedList" : "bulletList";
    while (open.length && (open.at(-1)?.level ?? 0) > entry.level) open.pop();
    let top = open.at(-1);
    if (top && top.level === entry.level && top.list.type !== type) {
      open.pop();
      top = open.at(-1);
    }
    if (!top || top.level < entry.level) {
      const list: JSONContent = {
        type,
        ...(entry.ordered ? { attrs: { start: entry.start } } : {}),
        content: [],
      };
      const parent = top?.list.content?.at(-1);
      if (parent) parent.content?.push(list);
      else lists.push(list);
      top = { level: entry.level, list };
      open.push(top);
    }
    top.list.content?.push({
      type: "listItem",
      attrs: { checked: entry.checked },
      content: [...entry.content],
    });
  }
  return lists;
}

function rowsOf(node: HtmlElement, out: HtmlElement[] = []): HtmlElement[] {
  for (const child of node.childNodes) {
    const next = element(child);
    if (!next || next.tagName === "table") continue;
    if (next.tagName === "tr") out.push(next);
    else rowsOf(next, out);
  }
  return out;
}

/** A cell holds inline content, so blocks inside it become its lines. */
function cellRuns(node: JSONContent, prefix = ""): Inline[] {
  if (node.type === "text") return [{ text: node.text ?? "", marks: node.marks ?? [] }];
  if (node.type === "paragraph" || node.type === "codeBlock" || node.type === "heading") {
    const runs = (node.content ?? []).flatMap((child) => cellRuns(child));
    return [{ text: prefix, marks: [] }, ...runs, { text: "\n", marks: [] }];
  }
  const bullet = node.type === "listItem" ? "- " : prefix;
  return (node.content ?? []).flatMap((child, index) =>
    cellRuns(child, index && node.type === "listItem" ? "" : bullet),
  );
}

export function tableNode(table: HtmlElement, look: Look, rules: readonly Rule[]): JSONContent[] {
  const rows: JSONContent[][][] = [];
  const spans: number[] = [];
  for (const tr of rowsOf(table)) {
    const row: JSONContent[][] = [];
    const skipSpanned = () => {
      while ((spans[row.length] ?? 0) > 0) {
        spans[row.length] = (spans[row.length] ?? 0) - 1;
        row.push([]);
      }
    };
    const rowLook = lookOf(look, "tr", declarations(tr, rules));
    for (const child of tr.childNodes as HtmlNode[]) {
      const cell = element(child);
      if (!cell || (cell.tagName !== "td" && cell.tagName !== "th")) continue;
      skipSpanned();
      const flow = new Flow(rules);
      flow.walk(cell.childNodes, lookOf(rowLook, cell.tagName, declarations(cell, rules)));
      const across = Number(attribute(cell, "colspan")) || 1;
      const down = (Number(attribute(cell, "rowspan")) || 1) - 1;
      for (let index = 0; index < Math.min(across, 50); index += 1) {
        spans[row.length] = down;
        row.push(index ? [] : flow.result());
      }
    }
    skipSpanned();
    if (row.length) rows.push(row);
  }
  const width = Math.max(0, ...rows.map((row) => row.length));
  // One column is a layout box, not a table.
  if (width < 2) return rows.flatMap((row) => row[0] ?? []);
  return [
    {
      type: "table",
      content: rows.map((row, rowIndex) => ({
        type: "tableRow",
        content: Array.from({ length: width }, (_, index) => {
          const runs = (row[index] ?? []).flatMap((block) => cellRuns(block));
          const content = textNodes(
            rowIndex
              ? runs
              : runs.map((run) => ({
                  ...run,
                  marks: run.marks.filter((mark) => mark.type !== "bold"),
                })),
          );
          return {
            type: "tableCell",
            attrs: { header: rowIndex === 0 },
            ...(content.length ? { content } : {}),
          };
        }),
      })),
    },
  ];
}
