import type { DefaultTreeAdapterTypes } from "parse5";
import { computedDeclarations, type Declarations, type Rule } from "./prompt-css";

export type HtmlNode = DefaultTreeAdapterTypes.ChildNode;
export type HtmlElement = DefaultTreeAdapterTypes.Element;

export interface Look {
  bold: boolean;
  italic: boolean;
  strike: boolean;
  mono: boolean;
  pre: boolean;
  href: string | null;
}

export const PLAIN: Look = {
  bold: false,
  italic: false,
  strike: false,
  mono: false,
  pre: false,
  href: null,
};

export function element(node: HtmlNode): HtmlElement | null {
  return "tagName" in node ? node : null;
}

export function attribute(node: HtmlElement, name: string): string | undefined {
  return node.attrs.find((entry) => entry.name === name)?.value;
}

export function classes(node: HtmlElement): string[] {
  return (attribute(node, "class") ?? "").split(" ").filter(Boolean);
}

export function declarations(node: HtmlElement, rules: readonly Rule[]): Declarations {
  return computedDeclarations(rules, node.tagName, classes(node), attribute(node, "style") ?? "");
}

const MONOSPACE = ["mono", "courier", "consolas", "menlo"];
const TAG_LOOKS: Record<string, Partial<Look>> = {
  b: { bold: true },
  strong: { bold: true },
  i: { italic: true },
  em: { italic: true },
  s: { strike: true },
  del: { strike: true },
  strike: { strike: true },
  code: { mono: true },
  kbd: { mono: true },
  samp: { mono: true },
  tt: { mono: true },
  pre: { mono: true, pre: true },
};

/** What the text inside this element looks like: inherited, then its tag, then its style. */
export function lookOf(parent: Look, tag: string, style: Declarations): Look {
  const look = { ...parent, ...TAG_LOOKS[tag] };
  const weight = style["font-weight"];
  if (weight) look.bold = weight.startsWith("bold") || Number(weight) >= 600;
  const slant = style["font-style"];
  if (slant) look.italic = slant === "italic" || slant === "oblique";
  const decoration = style["text-decoration-line"] ?? style["text-decoration"];
  if (decoration?.includes("line-through")) look.strike = true;
  const family = style["font-family"]?.split(",")[0];
  if (family) look.mono = MONOSPACE.some((name) => family.includes(name));
  const space = style["white-space"];
  if (space) look.pre = space.startsWith("pre") || space === "break-spaces";
  return look;
}

/** Text exactly as a preformatted block shows it, without the copy buttons chat apps put inside. */
export function preText(node: HtmlNode): string {
  if (node.nodeName === "#text") return "value" in node ? String(node.value) : "";
  const self = element(node);
  if (!self || self.tagName === "button") return "";
  if (self.tagName === "br") return "\n";
  const text = self.childNodes.map(preText).join("");
  const isLine = self.tagName === "div" || self.tagName === "p";
  return isLine && text && !text.endsWith("\n") ? `${text}\n` : text;
}

export function find(
  node: HtmlElement,
  test: (child: HtmlElement) => boolean,
): HtmlElement | undefined {
  for (const child of node.childNodes) {
    const next = element(child);
    if (!next) continue;
    if (test(next)) return next;
    const found = find(next, test);
    if (found) return found;
  }
  return undefined;
}
