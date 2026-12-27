import { parseRecommendedLabel } from "../../../shared/question";
import { i18n } from "./i18n.svelte";
import { renderMarkdown } from "./markdown/render";
import { extractTodoEntries } from "./run/todos";
import { subagentReport } from "./subagent-report";
import { textArg, toolArgs } from "./tool-presentation";
import type { DiffHunk, RunAction } from "./types";

const PLAIN_CACHE_LIMIT = 800;
const markdownPlainCache = new Map<string, string>();
const htmlPlainCache = new Map<string, string>();

const NAMED_ENTITIES: Readonly<Record<string, string>> = {
  amp: "&",
  apos: "'",
  gt: ">",
  lt: "<",
  nbsp: " ",
  quot: '"',
};

const BLOCK_CLOSERS = new Set([
  "p",
  "div",
  "li",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "pre",
  "blockquote",
  "tr",
  "section",
  "article",
  "figure",
  "figcaption",
  "dt",
  "dd",
]);

function decodeEntity(entity: string): string {
  if (entity.startsWith("#x") || entity.startsWith("#X")) {
    const code = Number.parseInt(entity.slice(2), 16);
    return Number.isInteger(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
  }
  if (entity.startsWith("#")) {
    const code = Number.parseInt(entity.slice(1), 10);
    return Number.isInteger(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
  }
  return NAMED_ENTITIES[entity.toLowerCase()] ?? `&${entity};`;
}

export function decodeHtmlEntities(text: string): string {
  let out = "";
  let cursor = 0;
  while (cursor < text.length) {
    const amp = text.indexOf("&", cursor);
    if (amp < 0) {
      out += text.slice(cursor);
      break;
    }
    out += text.slice(cursor, amp);
    const semi = text.indexOf(";", amp + 1);
    if (semi > amp + 1 && semi - amp <= 12) {
      out += decodeEntity(text.slice(amp + 1, semi));
      cursor = semi + 1;
    } else {
      out += "&";
      cursor = amp + 1;
    }
  }
  return out;
}

/** Extracts visible text from sanitized HTML while omitting code-block Copy buttons. */
export function stripHtmlText(html: string): string {
  if (!html) return "";
  const cached = htmlPlainCache.get(html);
  if (cached !== undefined) return cached;

  let out = "";
  let index = 0;
  let skippingButton = false;
  while (index < html.length) {
    const open = html.indexOf("<", index);
    if (open < 0) {
      if (!skippingButton) out += decodeHtmlEntities(html.slice(index));
      break;
    }
    if (!skippingButton && open > index) {
      out += decodeHtmlEntities(html.slice(index, open));
    }
    const close = html.indexOf(">", open + 1);
    if (close < 0) break;
    const rawTag = html.slice(open + 1, close).trim();
    const lower = rawTag.toLowerCase();
    index = close + 1;

    if (lower.startsWith("button") && lower.includes("code-copy")) {
      skippingButton = true;
      continue;
    }
    if (skippingButton && lower === "/button") {
      skippingButton = false;
      continue;
    }
    if (skippingButton) continue;

    if (lower === "br" || lower === "br/") {
      out += "\n";
      continue;
    }
    if (lower.startsWith("/")) {
      const name = lower.slice(1).split(" ")[0] ?? "";
      if (BLOCK_CLOSERS.has(name)) out += "\n";
    }
  }

  if (htmlPlainCache.size >= PLAIN_CACHE_LIMIT) htmlPlainCache.clear();
  htmlPlainCache.set(html, out);
  return out;
}

export function markdownPlainText(text: string): string {
  if (!text) return "";
  const key = `${i18n.locale}:${text}`;
  const cached = markdownPlainCache.get(key);
  if (cached !== undefined) return cached;
  const plain = stripHtmlText(renderMarkdown(text));
  if (markdownPlainCache.size >= PLAIN_CACHE_LIMIT) markdownPlainCache.clear();
  markdownPlainCache.set(key, plain);
  return plain;
}

function formatHunks(hunks: readonly DiffHunk[]): string {
  return hunks
    .map((hunk) =>
      [
        hunk.header,
        ...hunk.lines.map(
          (line) => `${line.kind === "add" ? "+" : line.kind === "del" ? "-" : " "}${line.text}`,
        ),
      ].join("\n"),
    )
    .join("\n");
}

export function formatInputValue(value: unknown): string {
  if (value === undefined) return "";
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

export function actionStructuredText(action: RunAction): string {
  const detail = action.detail;
  if (!detail) return "";
  const parts: string[] = [];
  if (detail.error) parts.push(detail.error);

  const showFullSubject = Boolean(
    action.subject &&
      (action.subject.length > 64 || action.subject.includes("\n") || Boolean(action.explanation)),
  );
  if (action.tool === "task") {
    const input = toolArgs(detail.input);
    const prompt = textArg(input, "prompt");
    const context = textArg(input, "context");
    const report = subagentReport(detail.resultData);
    if (prompt) parts.push(prompt);
    if (context) parts.push(context);
    if (report) {
      if (report.summary) parts.push(report.summary);
      for (const section of report.sections) parts.push(...section.items);
    }
  } else if (showFullSubject && action.subject) {
    parts.push(action.subject);
  }

  const data =
    detail.resultData && typeof detail.resultData === "object"
      ? (detail.resultData as Record<string, unknown>)
      : undefined;
  const dataKind = data?.kind;

  if (detail.patchFiles?.length) {
    for (const file of detail.patchFiles) {
      parts.push(file.from ? `${file.from} -> ${file.path}` : file.path);
      if (file.hunks.length > 0) parts.push(formatHunks(file.hunks));
    }
  } else if (dataKind === "question" && Array.isArray(data?.questions)) {
    const answers = Array.isArray(data.answers) ? data.answers : [];
    for (const q of data.questions) {
      if (typeof q === "object" && q !== null) {
        const rec = q as { header?: unknown; question?: unknown };
        if (typeof rec.header === "string") parts.push(rec.header);
        if (typeof rec.question === "string") parts.push(rec.question);
      }
    }
    for (const ans of answers) {
      if (typeof ans === "object" && ans !== null) {
        const rec = ans as { values?: unknown; customText?: unknown };
        if (Array.isArray(rec.values)) {
          for (const val of rec.values) {
            if (typeof val === "string") parts.push(parseRecommendedLabel(val).text.trim());
          }
        }
        if (typeof rec.customText === "string") parts.push(rec.customText);
      }
    }
  } else if (action.tool === "todo") {
    for (const entry of extractTodoEntries(data) ?? []) parts.push(entry.content);
  } else if (dataKind === "web_search" || typeof data?.answer === "string") {
    if (typeof data?.answer === "string") parts.push(data.answer);
    if (Array.isArray(data?.results)) {
      for (const result of data.results) {
        if (typeof result === "object" && result !== null) {
          const item = result as { title?: unknown; url?: unknown; snippet?: unknown };
          if (typeof item.title === "string") parts.push(item.title);
          if (typeof item.url === "string") parts.push(item.url);
          if (typeof item.snippet === "string") parts.push(item.snippet);
        }
      }
    }
  } else if (dataKind === "lsp" && Array.isArray(data?.locations)) {
    for (const loc of data.locations) {
      if (typeof loc === "object" && loc !== null) {
        const item = loc as { path?: unknown; line?: unknown; column?: unknown };
        if (typeof item.path === "string") parts.push(`${item.path}:${item.line}:${item.column}`);
      }
    }
  } else if (dataKind === "lsp" && Array.isArray(data?.symbols)) {
    for (const sym of data.symbols) {
      if (typeof sym === "object" && sym !== null) {
        const item = sym as { name?: unknown; detail?: unknown };
        if (typeof item.name === "string") parts.push(item.name);
        if (typeof item.detail === "string") parts.push(item.detail);
      }
    }
  } else if (action.tool === "glob" && detail.output && !detail.output.startsWith("No files")) {
    parts.push(detail.output);
  } else if (dataKind === "done" && typeof data?.summary === "string") {
    parts.push(data.summary);
    if (Array.isArray(data.evidence)) {
      for (const entry of data.evidence) {
        if (typeof entry === "string") parts.push(entry);
      }
    }
  } else if (detail.hunks?.length) {
    parts.push(formatHunks(detail.hunks));
  } else if (detail.output && action.tool !== "task") {
    parts.push(detail.output);
  }

  if (Array.isArray(data?.diagnostics)) {
    for (const diag of data.diagnostics) {
      if (typeof diag === "object" && diag !== null) {
        const d = diag as { path?: unknown; file?: unknown; message?: unknown };
        if (typeof d.path === "string") parts.push(d.path);
        else if (typeof d.file === "string") parts.push(d.file);
        if (typeof d.message === "string") parts.push(d.message);
      }
    }
  }

  return parts.filter(Boolean).join("\n");
}
