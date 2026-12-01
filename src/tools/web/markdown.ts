const NAMED_ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: " ",
};

const DROP_SUBTREE_TAGS = new Set([
  "script",
  "style",
  "noscript",
  "template",
  "svg",
  "nav",
  "footer",
  "aside",
]);

function isSpace(char: string): boolean {
  return char === " " || char === "\t" || char === "\n" || char === "\r" || char === "\f";
}

export function collapseInline(text: string): string {
  let out = "";
  let gap = false;
  for (const ch of text) {
    if (isSpace(ch)) {
      gap = true;
      continue;
    }
    if (gap && out.length > 0) out += " ";
    gap = false;
    out += ch;
  }
  return out;
}

function digitVal(ch: string): number {
  if (ch >= "0" && ch <= "9") return ch.charCodeAt(0) - 48;
  if (ch >= "a" && ch <= "f") return ch.charCodeAt(0) - 87;
  if (ch >= "A" && ch <= "F") return ch.charCodeAt(0) - 55;
  return -1;
}

function decodeEntity(name: string): string | undefined {
  const named = NAMED_ENTITIES[name.toLowerCase()];
  if (named !== undefined) return named;
  if (!name.startsWith("#")) return undefined;
  const body = name.slice(1);
  const hex = body.startsWith("x") || body.startsWith("X");
  const digits = hex ? body.slice(1) : body;
  if (digits.length === 0) return undefined;
  let code = 0;
  for (const ch of digits) {
    const val = digitVal(ch);
    if (val < 0 || val >= (hex ? 16 : 10)) return undefined;
    code = code * (hex ? 16 : 10) + val;
  }
  if (code === 0 || code > 0x10ffff) return "\uFFFD";
  return String.fromCodePoint(code);
}

export function decodeEntities(text: string): string {
  if (!text.includes("&")) return text;
  let out = "";
  let index = 0;
  while (index < text.length) {
    const amp = text.indexOf("&", index);
    if (amp < 0) {
      out += text.slice(index);
      break;
    }
    out += text.slice(index, amp);
    const semi = text.indexOf(";", amp + 1);
    if (semi < 0 || semi - amp > 12) {
      out += "&";
      index = amp + 1;
      continue;
    }
    const decoded = decodeEntity(text.slice(amp + 1, semi));
    if (decoded === undefined) {
      out += "&";
      index = amp + 1;
      continue;
    }
    out += decoded;
    index = semi + 1;
  }
  return out;
}

function parseAttributes(source: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  let i = 0;
  while (i < source.length) {
    while (i < source.length && isSpace(source[i] ?? "")) i += 1;
    if (i >= source.length) break;
    const start = i;
    while (i < source.length && !isSpace(source[i] ?? "") && source[i] !== "=") i += 1;
    const name = source.slice(start, i).toLowerCase();
    while (i < source.length && isSpace(source[i] ?? "")) i += 1;
    let value = "";
    if (source[i] === "=") {
      i += 1;
      while (i < source.length && isSpace(source[i] ?? "")) i += 1;
      const quote = source[i];
      if (quote === '"' || quote === "'") {
        i += 1;
        const vStart = i;
        while (i < source.length && source[i] !== quote) i += 1;
        value = source.slice(vStart, i);
        i += 1;
      } else {
        const vStart = i;
        while (i < source.length && !isSpace(source[i] ?? "")) i += 1;
        value = source.slice(vStart, i);
      }
    }
    if (name.length > 0) attrs[name] = decodeEntities(value);
  }
  return attrs;
}

export function parseTag(source: string) {
  let text = source.trim();
  if (text.startsWith("!") || text.startsWith("?")) return undefined;
  const closing = text.startsWith("/");
  if (closing) text = text.slice(1).trimStart();
  const selfClosing = text.endsWith("/");
  if (selfClosing) text = text.slice(0, -1);
  let i = 0;
  while (i < text.length && !isSpace(text[i] ?? "")) i += 1;
  const name = text.slice(0, i).toLowerCase();
  if (!name) return undefined;
  return { name, closing, selfClosing, attributes: parseAttributes(text.slice(i)) };
}

export function afterClosingTag(html: string, lower: string, name: string, from: number): number {
  const start = lower.indexOf(`</${name}`, from);
  if (start < 0) return html.length;
  const close = html.indexOf(">", start);
  return close < 0 ? html.length : close + 1;
}

function resolveHref(href: string | undefined, baseUrl: string | undefined): string | undefined {
  if (!href) return undefined;
  const trimmed = href.trim();
  if (!trimmed || trimmed.startsWith("#") || trimmed.toLowerCase().startsWith("javascript:")) {
    return undefined;
  }
  try {
    return baseUrl ? new URL(trimmed, baseUrl).href : new URL(trimmed).href;
  } catch {
    return trimmed;
  }
}

function cleanMarkdown(raw: string): string {
  const lines = raw.split("\n");
  const out: string[] = [];
  let inCode = false;
  let blankRun = 0;
  for (const line of lines) {
    if (line.trimStart().startsWith("```")) {
      inCode = !inCode;
      blankRun = 0;
      out.push(line.trimEnd());
      continue;
    }
    if (inCode) {
      out.push(line.replaceAll("\r", ""));
      continue;
    }
    const trimmed = line.trim();
    if (trimmed.length === 0) {
      blankRun += 1;
      if (blankRun <= 1 && out.length > 0) out.push("");
      continue;
    }
    blankRun = 0;
    out.push(trimmed);
  }
  while (out.at(-1) === "") out.pop();
  return out.join("\n");
}

/** Converts HTML into clean Markdown, stripping navigation/footer chrome while preserving headings, links, lists, tables, and code blocks. */
export function htmlToMarkdown(
  html: string,
  baseUrl?: string,
): { title: string; markdown: string } {
  const lower = html.toLowerCase();
  let title = "";
  let out = "";
  let i = 0;
  let inPre = false;
  let inInlineCode = false;
  let activeLink: { href: string; text: string } | undefined;
  let tableRowCells: string[] | undefined;
  let activeCell: string | undefined;

  const pushText = (raw: string): void => {
    const decoded = decodeEntities(raw);
    if (activeCell !== undefined) {
      activeCell += inPre ? decoded : collapseInline(decoded);
      return;
    }
    if (activeLink !== undefined) {
      activeLink.text += collapseInline(decoded);
      return;
    }
    if (inPre) {
      out += decoded;
    } else {
      const compact = collapseInline(decoded);
      if (compact.length > 0) {
        if (out.length > 0 && !out.endsWith("\n") && !out.endsWith(" ") && !out.endsWith("`")) {
          out += " ";
        }
        out += compact;
      }
    }
  };

  while (i < html.length) {
    const open = html.indexOf("<", i);
    if (open < 0) {
      pushText(html.slice(i));
      break;
    }
    if (open > i) pushText(html.slice(i, open));
    if (html.startsWith("<!--", open)) {
      const end = html.indexOf("-->", open + 4);
      i = end < 0 ? html.length : end + 3;
      continue;
    }
    const close = html.indexOf(">", open + 1);
    if (close < 0) {
      pushText(html.slice(open));
      break;
    }
    const tag = parseTag(html.slice(open + 1, close));
    i = close + 1;
    if (!tag) continue;

    if (!tag.closing && !tag.selfClosing && DROP_SUBTREE_TAGS.has(tag.name)) {
      i = afterClosingTag(html, lower, tag.name, i);
      continue;
    }
    if (!tag.closing && tag.name === "title") {
      const end = lower.indexOf("</title", i);
      const rawTitle = end < 0 ? html.slice(i) : html.slice(i, end);
      title = collapseInline(decodeEntities(rawTitle));
      i = end < 0 ? html.length : afterClosingTag(html, lower, "title", i);
      continue;
    }
    if (tag.name === "pre") {
      if (!tag.closing) {
        inPre = true;
        out += "\n\n```\n";
      } else if (inPre) {
        inPre = false;
        out += "\n```\n\n";
      }
      continue;
    }
    if (tag.name === "code" && !inPre) {
      if (!tag.closing && !inInlineCode) {
        inInlineCode = true;
        out += "`";
      } else if (tag.closing && inInlineCode) {
        inInlineCode = false;
        out += "`";
      }
      continue;
    }
    if (tag.name === "a") {
      if (!tag.closing) {
        const href = resolveHref(tag.attributes.href, baseUrl);
        if (href) activeLink = { href, text: "" };
      } else if (activeLink) {
        const label = collapseInline(activeLink.text);
        const formatted = label ? `[${label}](${activeLink.href})` : activeLink.href;
        activeLink = undefined;
        if (activeCell !== undefined) activeCell += formatted;
        else {
          if (out.length > 0 && !out.endsWith("\n") && !out.endsWith(" ")) out += " ";
          out += formatted;
        }
      }
      continue;
    }
    if (tag.name === "tr") {
      if (!tag.closing) tableRowCells = [];
      else if (tableRowCells && tableRowCells.length > 0) {
        out += `\n| ${tableRowCells.join(" | ")} |`;
        tableRowCells = undefined;
      }
      continue;
    }
    if (tag.name === "td" || tag.name === "th") {
      if (!tag.closing) activeCell = "";
      else if (activeCell !== undefined) {
        tableRowCells?.push(collapseInline(activeCell).replaceAll("|", "\\|"));
        activeCell = undefined;
      }
      continue;
    }
    if (
      tag.name === "h1" ||
      tag.name === "h2" ||
      tag.name === "h3" ||
      tag.name === "h4" ||
      tag.name === "h5" ||
      tag.name === "h6"
    ) {
      const level = Number(tag.name.slice(1));
      if (!tag.closing) out += `\n\n${"#".repeat(level)} `;
      else out += "\n\n";
      continue;
    }
    if (tag.name === "li") {
      if (!tag.closing) out += "\n- ";
      else out += "\n";
      continue;
    }
    if (tag.name === "blockquote") {
      if (!tag.closing) out += "\n\n> ";
      else out += "\n\n";
      continue;
    }
    if (tag.name === "hr") {
      out += "\n\n---\n\n";
      continue;
    }
    if (tag.name === "br") {
      out += "\n";
      continue;
    }
    if (
      tag.name === "p" ||
      tag.name === "div" ||
      tag.name === "section" ||
      tag.name === "article" ||
      tag.name === "main" ||
      tag.name === "ul" ||
      tag.name === "ol" ||
      tag.name === "table"
    ) {
      out += "\n\n";
    }
  }

  return { title, markdown: cleanMarkdown(out) };
}
