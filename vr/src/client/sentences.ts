import { marked } from "marked";
import { type DefaultTreeAdapterMap, parseFragment } from "parse5";

type Node = DefaultTreeAdapterMap["node"];

const SILENT = new Set([
  "pre",
  "code",
  "script",
  "style",
  "table",
  "img",
  "svg",
  "iframe",
  "button",
  "input",
]);
const BLOCK = new Set([
  "p",
  "li",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "div",
  "br",
  "blockquote",
  "summary",
  "status",
  "complete",
  "section",
  "ul",
  "ol",
]);

function textOf(node: Node): string {
  if ("value" in node) return node.value;
  if (!("childNodes" in node)) return "";
  return node.childNodes.map(textOf).join("");
}

function walk(node: Node, out: string[]): void {
  if ("value" in node) {
    out.push(node.value);
    return;
  }
  if (SILENT.has(node.nodeName)) return;
  if (node.nodeName === "a" && "attrs" in node) {
    const href = node.attrs.find((one) => one.name === "href")?.value ?? "";
    // A bare address is its own text: never read it aloud.
    if (href.endsWith(textOf(node))) return;
  }
  if ("childNodes" in node) for (const child of node.childNodes) walk(child, out);
  if (BLOCK.has(node.nodeName)) out.push("\n");
}

/** What a person would say from Markdown or HTML: no tags, code or addresses. */
export function speakable(markdown: string): string {
  const out: string[] = [];
  walk(parseFragment(marked.parse(markdown, { async: false })), out);
  return out
    .join("")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .join("\n");
}

const sentenceBreaks = new Intl.Segmenter(undefined, { granularity: "sentence" });
const words = new Intl.Segmenter(undefined, { granularity: "word" });
const ENDS = [".", "!", "?", "…"];
const HARD_ENDS = ["。", "！", "？"];

export function split(text: string): string[] {
  return [...sentenceBreaks.segment(text)]
    .map((one) => one.segment.trim())
    .filter((one) => [...words.segment(one)].some((word) => word.isWordLike));
}

export interface Sentences {
  /** Sentences that became complete with this piece. */
  push(delta: string): string[];
  /** The rest at the end of a message; `full` is used when nothing was streamed. */
  finish(full?: string): string[];
  /** The stream restarts: what was already said is not said again. */
  reset(): void;
  discard(): void;
}

// ponytail: each piece reparses the whole message; fine for spoken replies of a few sentences.
export function createSentences(): Sentences {
  let raw = "";
  let count = 0;
  let said: string[] = [];
  let skip = new Set<string>();

  const take = (all: string[], upTo: number): string[] => {
    const fresh = all.slice(count, upTo).filter((one) => !skip.has(one));
    count = Math.max(count, upTo);
    said.push(...fresh);
    return fresh;
  };
  const clear = () => {
    raw = "";
    count = 0;
    said = [];
    skip = new Set();
  };
  return {
    push(delta) {
      raw += delta;
      const all = split(speakable(raw));
      const tail = all.at(-1);
      if (tail === undefined) return [];
      // "3." may still become "3.5": a full stop closes only when something follows it.
      const closed =
        HARD_ENDS.some((end) => tail.endsWith(end)) ||
        (ENDS.some((end) => tail.endsWith(end)) && raw.trimEnd().length < raw.length);
      return take(all, closed ? all.length : all.length - 1);
    },
    finish(full) {
      if (raw === "" && full !== undefined) raw = full;
      const all = split(speakable(raw));
      const out = take(all, all.length);
      clear();
      return out;
    },
    reset() {
      skip = new Set([...skip, ...said]);
      raw = "";
      count = 0;
    },
    discard: clear,
  };
}
