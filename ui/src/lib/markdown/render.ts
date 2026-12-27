import { Marked } from "marked";
import { i18n, t } from "../i18n.svelte";
import { workspaceMediaUrl } from "../ide/media-url";
import {
  type FileTag,
  fileHref,
  fileMark,
  fileTag,
  leadingFile,
  linkedFile,
  nextRoot,
} from "../link-tags/file-path";
import { type LinkMark, linkMarkClass } from "../link-tags/marks";
import { linkReferences } from "../link-tags/references";
import { linkMark, linkTag } from "../link-tags/tag";
import { isSafeUrl, sanitizeHtml } from "./sanitize";
import {
  formatSummaryDestinationLabel,
  parseSummaryDestination,
  type SummaryDestination,
} from "./summary-navigation";
import { answerSyntax } from "./syntax";

const LANGUAGE = /^[a-z0-9_+#.-]{1,24}$/i;
const MAX_BLOCK_CACHE = 512;
const MAX_CACHED_BLOCK_CHARS = 32_768;
const FLECTEN_SCHEME = "flecten://";
/** What Markdown leaves out of an address it turns into a link by itself. */
const WRITTEN_AS = ["", "mailto:", "http://"];
const blockCache = new Map<string, string>();

export function clearMarkdownBlockCache(): void {
  blockCache.clear();
}

function getCachedBlock(key: string): string | undefined {
  const hit = blockCache.get(key);
  if (hit === undefined) return undefined;
  blockCache.delete(key);
  blockCache.set(key, hit);
  return hit;
}

function setCachedBlock(key: string, html: string): void {
  if (blockCache.size >= MAX_BLOCK_CACHE) {
    const oldest = blockCache.keys().next().value;
    if (oldest !== undefined) blockCache.delete(oldest);
  }
  blockCache.set(key, html);
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function renderFlectenLink(
  href: string,
  destination: SummaryDestination,
  labelHtml?: string,
  tooltip?: string,
): string {
  const label = labelHtml ?? escapeHtml(formatSummaryDestinationLabel(destination));
  const tip = tooltip ?? href;
  const look =
    destination.kind === "file"
      ? linkMarkClass(fileMark(destination.path))
      : `is-app ${linkMarkClass(APP_MARKS[destination.kind])}`;
  return `<a href="${escapeHtml(href)}" class="flecten-nav-link context-chip ${look}" data-tooltip="${escapeHtml(tip)}">${label}</a>`;
}

const APP_MARKS: Readonly<Record<Exclude<SummaryDestination["kind"], "file">, LinkMark>> = {
  settings: "settings",
  models: "settings",
  panel: "panel",
};

const REMOTE = /^(?:https?:)?\/\//i;
const SCHEME = /^[a-z][a-z0-9+.-]*:/i;
/** An address of another application, such as `vscode://`. */
const APP_ADDRESS = /^[a-z][a-z0-9+.-]*:\/\//i;
const LINE_BREAKS = new Set(["<br>", "<br/>", "<br />"]);

/** A project path as written in Markdown, served to the window by the media protocol. */
function projectImage(path: string): string {
  try {
    return workspaceMediaUrl(decodeURIComponent(path));
  } catch {
    return workspaceMediaUrl(path);
  }
}

/** A file as its icon and name; the whole path is in the tooltip and in what gets copied. */
function renderFile(file: FileTag, label = escapeHtml(file.label)): string {
  const place = escapeHtml(file.lines ? `${file.path}:${file.lines}` : file.path);
  return `<a href="${escapeHtml(fileHref(file))}" class="file-chip context-chip ${linkMarkClass(fileMark(file.path))}" data-tooltip="${place}">${label}</a>`;
}

function readBareFlectenUrl(src: string): string | null {
  if (!src.startsWith(FLECTEN_SCHEME)) return null;
  let end = FLECTEN_SCHEME.length;
  while (end < src.length) {
    const ch = src[end] ?? "";
    if (
      ch <= " " ||
      ch === ")" ||
      ch === "]" ||
      ch === "}" ||
      ch === "," ||
      ch === ";" ||
      ch === '"' ||
      ch === "'" ||
      ch === "`" ||
      ch === "<" ||
      ch === ">"
    ) {
      break;
    }
    end += 1;
  }
  while (
    end > FLECTEN_SCHEME.length &&
    (src[end - 1] === "." || src[end - 1] === "!" || src[end - 1] === "?")
  ) {
    end -= 1;
  }
  const candidate = src.slice(0, end);
  return parseSummaryDestination(candidate) ? candidate : null;
}

function codeBlock(text: string, lang: string | undefined): string {
  const language = lang?.trim().split(/\s+/)[0] ?? "";
  const safeLanguage = language && LANGUAGE.test(language) ? language.toLowerCase() : "";
  const label = safeLanguage || "text";
  const className = safeLanguage ? ` class="language-${safeLanguage}"` : "";
  const copyName = escapeHtml(safeLanguage ? t("Copy code: {0}", [safeLanguage]) : t("Copy code"));
  const source = escapeHtml(text);
  const head = `<div class="code-head"><span class="code-lang">${label}</span><button type="button" class="code-copy" aria-label="${copyName}">${escapeHtml(t("Copy"))}</button></div>`;
  const code = `<pre><code${className}>${source}</code></pre>`;
  if (safeLanguage === "mermaid") {
    return `<figure class="code-block diagram mermaid-diagram">${head}<div class="mermaid-canvas">${code}</div><details class="diagram-source"><summary>${escapeHtml(t("Diagram source"))}</summary><pre><code class="language-mermaid">${source}</code></pre></details></figure>\n`;
  }
  return `<div class="code-block">${head}${code}</div>\n`;
}

const parser = new Marked({
  async: false,
  gfm: true,
  breaks: false,
  renderer: {
    html({ text }) {
      // A table cell has no other way to break a line.
      return LINE_BREAKS.has(text.trim().toLowerCase()) ? "<br>" : escapeHtml(text);
    },
    codespan({ text }) {
      const candidate = text.trim().replaceAll("&amp;", "&");
      const destination = candidate.toLowerCase().startsWith(FLECTEN_SCHEME)
        ? parseSummaryDestination(candidate)
        : null;
      if (destination) return renderFlectenLink(candidate, destination);
      const file = fileTag(text);
      return file ? renderFile(file) : `<code>${escapeHtml(text)}</code>`;
    },
    link({ href, title, text, tokens, ...token }) {
      // A remote picture is drawn as a link of its own, and links do not nest.
      const label = this.parser.parseInline(
        tokens.map((part) =>
          part.type === "image" && REMOTE.test(part.href)
            ? { type: "text", raw: part.raw, text: part.text || part.href }
            : part,
        ),
      );
      const url = isSafeUrl(href ?? "", "link");
      if (!url) {
        // It does not open, but the person can still read and copy where it leads.
        const shown = href && href !== text && APP_ADDRESS.test(href);
        return shown ? `${label} (<code>${escapeHtml(href)}</code>)` : label;
      }
      const destination = url.toLowerCase().startsWith(FLECTEN_SCHEME)
        ? parseSummaryDestination(url)
        : null;
      // The real address always comes first: a title may claim another one.
      const claimed = title ? `${url} (${title})` : "";
      if (destination) return renderFlectenLink(url, destination, label, claimed || url);
      const picture = tokens.some((token) => token.type === "image");
      const file = picture ? null : linkedFile(url);
      if (file) {
        // Words that only repeat the path make a tag; other words stay as they are.
        const written = fileTag(text)?.path ?? text;
        const repeats = file.path === written || file.path.endsWith(`/${written}`);
        return renderFile(file, repeats ? undefined : label);
      }
      // An address without words of its own becomes a tag; a named link keeps its words.
      const bare = WRITTEN_AS.some((prefix) => prefix + text === url);
      const tag = bare ? linkTag(url) : null;
      // `#12` in a pull request already says what it is.
      const plain = picture || "reference" in token;
      const mark = tag?.mark ?? (plain ? null : linkMark(url));
      const hint = claimed || (mark ? url : "");
      const attributes = [
        `href="${escapeHtml(url)}"`,
        ...(mark ? [`class="${tag ? "link-tag " : ""}${linkMarkClass(mark)}"`] : []),
        ...(hint ? [`data-tooltip="${escapeHtml(hint)}"`] : []),
        'rel="noreferrer noopener" target="_blank"',
      ];
      return `<a ${attributes.join(" ")}>${tag ? escapeHtml(tag.label) : label}</a>`;
    },
    image({ href, title, text }) {
      const url = isSafeUrl(href ?? "", "image");
      if (!url) return escapeHtml(text);
      // The window loads nothing from outside, so a remote picture stays a link to it.
      if (REMOTE.test(url)) {
        return `<a href="${escapeHtml(url)}" data-tooltip="${escapeHtml(url)}" rel="noreferrer noopener" target="_blank">${escapeHtml(text || url)}</a>`;
      }
      const src = SCHEME.test(url) ? url : projectImage(url);
      const titleAttribute = title ? ` data-tooltip="${escapeHtml(title)}"` : "";
      return `<img src="${escapeHtml(src)}" alt="${escapeHtml(text)}"${titleAttribute}>`;
    },
    code({ text, lang }) {
      return codeBlock(text, lang);
    },
  },
});

parser.use({
  extensions: [
    {
      name: "filePath",
      level: "inline",
      start: nextRoot,
      tokenizer(src: string, before) {
        // In the middle of a word it is a part of another path.
        const glued = before.at(-1)?.raw.at(-1)?.trim();
        const inside = this.lexer.state.inLink || (glued && glued !== "(");
        const path = inside ? null : leadingFile(src);
        return path ? { type: "filePath", raw: path } : undefined;
      },
      renderer: ({ raw }) => {
        const file = fileTag(raw);
        return file ? renderFile(file) : escapeHtml(raw);
      },
    },
    {
      name: "flectenLink",
      level: "inline",
      start(src: string) {
        const index = src.indexOf(FLECTEN_SCHEME);
        return index >= 0 ? index : undefined;
      },
      tokenizer(src: string) {
        const href = readBareFlectenUrl(src);
        if (!href) return undefined;
        const destination = parseSummaryDestination(href);
        if (!destination) return undefined;
        return { type: "flectenLink", raw: href, href, destination };
      },
      renderer(token) {
        const entry = token as unknown as { href: string; destination: SummaryDestination };
        return renderFlectenLink(entry.href, entry.destination);
      },
    },
  ],
});

parser.use(answerSyntax);

/** Text that the parser cannot take, such as thousands of nested quotes, is shown as it is. */
function asWritten(text: string): string {
  return `<pre><code>${escapeHtml(text)}</code></pre>`;
}

/** A code block in two parts, so that a growing one keeps its header and its Copy button. */
export function splitCodeBlock(html: string): { head: string; body: string } | undefined {
  const open = '<div class="code-block">';
  const cut = html.indexOf("<pre>");
  if (!html.startsWith(open) || cut < 0) return undefined;
  return { head: html.slice(open.length, cut), body: html.slice(cut, html.lastIndexOf("</div>")) };
}

export function renderMarkdown(text: string): string {
  try {
    const html = parser.parse(text);
    return typeof html === "string" ? sanitizeHtml(html) : "";
  } catch {
    return asWritten(text);
  }
}

/** `repository` turns GitHub's short references, such as `#12`, into links to it. */
export function renderMarkdownBlocks(
  text: string,
  streaming = false,
  repository?: { host: string; repo: string },
): string[] {
  if (!text) return [];
  try {
    return parseBlocks(text, streaming, repository);
  } catch {
    return [asWritten(text)];
  }
}

function parseBlocks(
  text: string,
  streaming: boolean,
  repository: { host: string; repo: string } | undefined,
): string[] {
  const parsed = parser.lexer(text);
  const tokens = repository
    ? Object.assign(linkReferences(parsed, repository.host, repository.repo), {
        links: parsed.links,
      })
    : parsed;
  const renderable = tokens.filter((token) => token.type !== "space" && token.type !== "def");
  if (renderable.length === 0) return [];
  const linksKey = Object.keys(tokens.links).length > 0 ? JSON.stringify(tokens.links) : "";
  const place = repository ? `${repository.host}/${repository.repo}` : "";
  const prefix = `${i18n.locale}\0${linksKey}\0${place}\0`;
  const lastIndex = renderable.length - 1;
  const blocks: string[] = [];
  for (let index = 0; index < renderable.length; index += 1) {
    const token = renderable[index];
    if (!token) continue;
    const cacheable =
      (!streaming || index < lastIndex) && token.raw.length <= MAX_CACHED_BLOCK_CHARS;
    const key = cacheable ? `${prefix}${token.raw}` : "";
    if (cacheable) {
      const cached = getCachedBlock(key);
      if (cached !== undefined) {
        if (cached.length > 0) blocks.push(cached);
        continue;
      }
    }
    const slice = Object.assign([token], { links: tokens.links });
    const html = parser.parser(slice);
    if (typeof html !== "string") continue;
    const clean = sanitizeHtml(html);
    const result = clean.trim().length > 0 ? clean : "";
    if (cacheable) setCachedBlock(key, result);
    if (result.length > 0) blocks.push(result);
  }
  return blocks;
}
