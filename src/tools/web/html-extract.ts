import { afterClosingTag, collapseInline, decodeEntities, parseTag } from "./markdown";

export type SearchResult = { title: string; url: string; snippet: string };

const BLOCK_TAGS = new Set(
  "address article aside blockquote br dd div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section table td th tr ul".split(
    " ",
  ),
);
const SKIP_TAGS = new Set(["script", "style", "noscript", "template"]);

function isSpace(char: string): boolean {
  return char === " " || char === "\t" || char === "\n" || char === "\r" || char === "\f";
}

function tidy(text: string): string {
  return text
    .split("\n")
    .map((line) => collapseInline(line))
    .filter((line) => line.length > 0)
    .join("\n");
}

function classNames(value: string | undefined): string[] {
  if (value === undefined) return [];
  const names: string[] = [];
  let token = "";
  for (const char of value) {
    if (isSpace(char)) {
      if (token.length > 0) names.push(token);
      token = "";
    } else token += char;
  }
  if (token.length > 0) names.push(token);
  return names;
}

function closingTag(html: string, lower: string, name: string, from: number): number {
  const start = lower.indexOf(`</${name}`, from);
  return start < 0 ? html.length : start;
}

export function htmlToText(html: string): { title: string; text: string } {
  const lower = html.toLowerCase();
  let title = "";
  let output = "";
  let index = 0;
  while (index < html.length) {
    const open = html.indexOf("<", index);
    if (open < 0) {
      output += decodeEntities(html.slice(index));
      break;
    }
    output += decodeEntities(html.slice(index, open));
    if (html.startsWith("<!--", open)) {
      const end = html.indexOf("-->", open + 4);
      index = end < 0 ? html.length : end + 3;
      continue;
    }
    const close = html.indexOf(">", open + 1);
    if (close < 0) {
      output += decodeEntities(html.slice(open));
      break;
    }
    const tag = parseTag(html.slice(open + 1, close));
    if (tag === undefined) {
      index = close + 1;
      continue;
    }
    if (!tag.closing && !tag.selfClosing && SKIP_TAGS.has(tag.name)) {
      index = afterClosingTag(html, lower, tag.name, close + 1);
      continue;
    }
    if (!tag.closing && tag.name === "title") {
      const start = lower.indexOf("</title", close + 1);
      const raw = start < 0 ? html.slice(close + 1) : html.slice(close + 1, start);
      title = collapseInline(decodeEntities(raw));
      index = start < 0 ? html.length : afterClosingTag(html, lower, "title", close + 1);
      continue;
    }
    if (tag.name === "br" || BLOCK_TAGS.has(tag.name)) output += "\n";
    index = close + 1;
  }
  return { title, text: tidy(output) };
}

function resultUrl(href: string): string {
  let value = href.trim();
  if (value.startsWith("//")) value = `https:${value}`;
  else if (value.startsWith("/")) value = `https://duckduckgo.com${value}`;
  if (value.includes("duckduckgo.com/l/")) {
    const marker = "uddg=";
    const start = value.indexOf(marker);
    if (start >= 0) {
      let encoded = value.slice(start + marker.length);
      const amp = encoded.indexOf("&");
      if (amp >= 0) encoded = encoded.slice(0, amp);
      try {
        return decodeURIComponent(encoded);
      } catch {
        return encoded;
      }
    }
  }
  return value;
}

export function parseSearchResults(html: string, maxResults = 8): SearchResult[] {
  const lower = html.toLowerCase();
  const results: SearchResult[] = [];
  let pending: { title: string; url: string } | undefined;
  let index = 0;
  while (index < html.length && results.length < maxResults) {
    const open = html.indexOf("<", index);
    if (open < 0) break;
    if (html.startsWith("<!--", open)) {
      const end = html.indexOf("-->", open + 4);
      index = end < 0 ? html.length : end + 3;
      continue;
    }
    const close = html.indexOf(">", open + 1);
    if (close < 0) break;
    const tag = parseTag(html.slice(open + 1, close));
    if (tag === undefined || tag.closing || tag.selfClosing) {
      index = close + 1;
      continue;
    }
    const classes = classNames(tag.attributes.class);
    if (classes.includes("result__a")) {
      if (pending !== undefined) results.push({ ...pending, snippet: "" });
      const end = closingTag(html, lower, tag.name, close + 1);
      pending = {
        title: collapseInline(htmlToText(html.slice(close + 1, end)).text),
        url: resultUrl(tag.attributes.href ?? ""),
      };
      index = afterClosingTag(html, lower, tag.name, close + 1);
      continue;
    }
    if (classes.includes("result__snippet") && pending !== undefined) {
      const end = closingTag(html, lower, tag.name, close + 1);
      results.push({
        ...pending,
        snippet: collapseInline(htmlToText(html.slice(close + 1, end)).text),
      });
      pending = undefined;
      index = afterClosingTag(html, lower, tag.name, close + 1);
      continue;
    }
    index = close + 1;
  }
  if (pending !== undefined && results.length < maxResults)
    results.push({ ...pending, snippet: "" });
  return results.slice(0, maxResults);
}
