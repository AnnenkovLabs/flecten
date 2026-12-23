import { gitTag } from "./git-hosts";
import type { LinkMark } from "./marks";
import { serviceTag } from "./services";

export interface LinkTag {
  mark: LinkMark;
  label: string;
}

/** An address taken apart: the readable path segments next to the parsed URL. */
export interface Address {
  url: URL;
  host: string;
  path: string[];
}

const MAX_LABEL = 80;

function decode(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

function short(label: string): string {
  return label.length > MAX_LABEL ? `${label.slice(0, MAX_LABEL - 1)}…` : label;
}

const LOCAL_HOSTS = new Set(["localhost", "127.0.0.1", "0.0.0.0", "[::1]"]);

/** An address without a logo of its own always shows its host, so nothing can pose as another site. */
function plainTag({ url, path }: Address): LinkTag {
  const last = path.at(-1);
  const place = path.length > 1 ? `/…/${last}` : last ? `/${last}` : "";
  const local = LOCAL_HOSTS.has(url.hostname) || url.hostname.endsWith(".localhost");
  return { mark: local ? "local" : "web", label: `${url.host}${place}` };
}

function read(href: string): LinkTag | null {
  const url = URL.parse(href);
  if (!url) return null;
  if (url.protocol === "mailto:") {
    const label = decode(url.pathname);
    return label ? { mark: "mail", label } : null;
  }
  if ((url.protocol !== "https:" && url.protocol !== "http:") || !url.host) return null;
  const host = url.hostname.startsWith("www.") ? url.hostname.slice(4) : url.hostname;
  const address: Address = { url, host, path: url.pathname.split("/").filter(Boolean).map(decode) };
  // Another port on a known host is another service.
  const known = url.port ? null : (gitTag(address) ?? serviceTag(address));
  return known ?? plainTag(address);
}

/** What a bare address shows instead of itself: whose it is, and the one thing it points to. */
export function linkTag(href: string): LinkTag | null {
  const found = read(href);
  return found && { mark: found.mark, label: short(found.label) };
}

/** The logo for a link that already has words of its own; an unknown site gets the globe. */
export function linkMark(href: string): LinkMark | null {
  return read(href)?.mark ?? null;
}

const SCHEMES = ["https://", "http://"];
const STOP = new Set(["<", ">", '"', "`", "\\", "^", "{", "}", "|", "\ufffc"]);
const TRAILING = new Set([".", ",", ":", ";", "!", "?", "'", "*", "_", "~", "…", "»", "”", "’"]);
const PAIRS: Readonly<Record<string, string>> = { ")": "(", "]": "[" };

function isWordChar(char: string | undefined): boolean {
  return char !== undefined && char.toLowerCase() !== char.toUpperCase();
}

/** Where the address that starts at `start` ends, without the punctuation of the sentence. */
function endOf(text: string, start: number): number {
  let end = start;
  while (end < text.length && (text[end] ?? "").trim() && !STOP.has(text[end] ?? "")) end += 1;
  while (end > start) {
    const last = text[end - 1] ?? "";
    const opening = PAIRS[last];
    if (opening) {
      const inside = text.slice(start, end);
      if (inside.split(last).length <= inside.split(opening).length) break;
    } else if (!TRAILING.has(last)) break;
    end -= 1;
  }
  return end;
}

export interface FoundLink {
  start: number;
  end: number;
  href: string;
}

/** The web addresses written out in a plain text. */
export function findLinks(text: string): FoundLink[] {
  const links: FoundLink[] = [];
  let from = 0;
  while (from < text.length) {
    const start = text.indexOf("http", from);
    if (start < 0) break;
    const scheme = SCHEMES.find((value) => text.startsWith(value, start));
    if (!scheme || isWordChar(text[start - 1])) {
      from = start + 4;
      continue;
    }
    const end = endOf(text, start);
    const href = text.slice(start, end);
    if (end > start + scheme.length && linkTag(href)) links.push({ start, end, href });
    from = Math.max(end, start + scheme.length);
  }
  return links;
}

export type TextPart = { text: string; href?: undefined } | { href: string };

/** A plain text as the pieces between its addresses. */
export function splitLinks(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let at = 0;
  for (const link of findLinks(text)) {
    if (link.start > at) parts.push({ text: text.slice(at, link.start) });
    parts.push({ href: link.href });
    at = link.end;
  }
  if (at < text.length) parts.push({ text: text.slice(at) });
  return parts;
}

/** A chat title or another single line, with its addresses shortened to their labels. */
export function shortLinks(text: string): string {
  return splitLinks(text)
    .map((part) => (part.href === undefined ? part.text : (linkTag(part.href)?.label ?? part.href)))
    .join("");
}
