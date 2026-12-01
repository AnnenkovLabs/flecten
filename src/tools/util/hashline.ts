export interface HashRef {
  line: number;
  hash: string;
}

/** One hashline operation; `start` and `end` are `LINE:HH` references from hashline read output. */
export interface HashEditOp {
  readonly op: "replace" | "delete" | "insert_after";
  readonly start: string;
  readonly end?: string | undefined;
  readonly content?: string | undefined;
}

export type HashEditResult =
  | { ok: true; body: string; applied: number }
  | { ok: false; error: string };

interface Line {
  text: string;
  ending: "" | "\n" | "\r\n";
}

interface Planned {
  readonly index: number;
  readonly start: number;
  readonly end: number;
  readonly insert: boolean;
  readonly lines: readonly string[];
}

/** Deterministic 2-char lowercase hex hash of one line (FNV-1a folded to 8 bits). */
export function hashLine(line: string): string {
  let hash = 0x811c9dc5;
  for (let index = 0; index < line.length; index += 1) {
    hash ^= line.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  const h16 = ((hash >>> 16) ^ (hash & 0xffff)) & 0xffff;
  const byte = ((h16 >>> 8) ^ (h16 & 0xff)) & 0xff;
  return byte.toString(16).padStart(2, "0");
}

export function formatHashline(lineNumber: number, content: string): string {
  return `${lineNumber}:${hashLine(content)}|${content}`;
}

function isDigit(code: number): boolean {
  return code >= 48 && code <= 57;
}

function isHex(code: number): boolean {
  return isDigit(code) || (code >= 97 && code <= 102) || (code >= 65 && code <= 70);
}

/** Line number and hash of `42:a3` or `42#a3`; a copied `42:a3|text` prefix is accepted too. */
export function parseHashRef(ref: string): HashRef | undefined {
  const text = ref.trim();
  let index = 0;
  while (index < text.length && isDigit(text.charCodeAt(index))) index += 1;
  if (index === 0 || (text[index] !== ":" && text[index] !== "#")) return undefined;
  if (!isHex(text.charCodeAt(index + 1)) || !isHex(text.charCodeAt(index + 2))) return undefined;
  const rest = text.slice(index + 3);
  if (rest.length > 0 && !rest.startsWith("|") && !rest.startsWith(":")) return undefined;
  const line = Number.parseInt(text.slice(0, index), 10);
  if (!Number.isSafeInteger(line) || line < 1) return undefined;
  return { line, hash: text.slice(index + 1, index + 3).toLowerCase() };
}

/** Drops a copied `42:a3|` or `42#a3:` prefix so pasted hashline output still matches the file. */
export function stripHashlinePrefix(line: string): string {
  let index = 0;
  while (index < line.length && isDigit(line.charCodeAt(index))) index += 1;
  if (index === 0) return line;
  const separator = line[index];
  if (separator !== ":" && separator !== "#") return line;
  if (!isHex(line.charCodeAt(index + 1)) || !isHex(line.charCodeAt(index + 2))) return line;
  const close = line[index + 3];
  if ((separator === ":" && close === "|") || (separator === "#" && close === ":")) {
    return line.slice(index + 4);
  }
  return line;
}

function splitLines(body: string): Line[] {
  const lines: Line[] = [];
  let start = 0;
  while (start < body.length) {
    const newline = body.indexOf("\n", start);
    if (newline < 0) {
      lines.push({ text: body.slice(start), ending: "" });
      break;
    }
    const crlf = newline > start && body[newline - 1] === "\r";
    lines.push({
      text: body.slice(start, crlf ? newline - 1 : newline),
      ending: crlf ? "\r\n" : "\n",
    });
    start = newline + 1;
  }
  return lines;
}

function contentLines(content: string): string[] {
  if (content.length === 0) return [];
  const normalized = content.replaceAll("\r\n", "\n");
  return (normalized.endsWith("\n") ? normalized.slice(0, -1) : normalized).split("\n");
}

function conflicts(left: Planned, right: Planned): boolean {
  if (left.insert && right.insert) return left.start === right.start;
  if (!left.insert && !right.insert) return left.start <= right.end && right.start <= left.end;
  const range = left.insert ? right : left;
  const point = left.insert ? left.start : right.start;
  return range.start <= point && point < range.end;
}

/**
 * Applies hashline edits atomically: every reference is checked against the current file first,
 * and one stale hash rejects the whole batch with the current `LINE:HH|text` of that line.
 * Edits apply bottom-up and keep each line's own ending, so CRLF and mixed files stay intact.
 */
export function applyHashEdits(body: string, edits: readonly HashEditOp[]): HashEditResult {
  if (edits.length === 0) return { ok: false, error: "hashEdits must contain at least one edit" };
  const lines = splitLines(body);
  const fallback: "\n" | "\r\n" = body.includes("\r\n") ? "\r\n" : "\n";
  const errors: string[] = [];
  const planned: Planned[] = [];
  const check = (index: number, label: string, raw: string): number | undefined => {
    const ref = parseHashRef(raw);
    if (!ref) {
      errors.push(`Edit ${index + 1}: ${label} "${raw}" is not a LINE:HH reference`);
      return undefined;
    }
    const line = lines[ref.line - 1];
    if (!line) {
      errors.push(
        `Edit ${index + 1}: ${label} line ${ref.line} is past the end (${lines.length} lines)`,
      );
      return undefined;
    }
    if (hashLine(line.text) !== ref.hash) {
      errors.push(
        `Edit ${index + 1}: ${label} ${ref.line}:${ref.hash} is stale; the line is now ${formatHashline(ref.line, line.text)}`,
      );
      return undefined;
    }
    return ref.line;
  };
  for (const [index, edit] of edits.entries()) {
    const start = check(index, "start", edit.start);
    if (edit.op === "insert_after") {
      if (edit.end !== undefined) errors.push(`Edit ${index + 1}: insert_after takes no end`);
      else if (start !== undefined) {
        planned.push({
          index,
          start,
          end: start,
          insert: true,
          lines: contentLines(edit.content ?? ""),
        });
      }
      continue;
    }
    const end = edit.end === undefined ? start : check(index, "end", edit.end);
    if (start === undefined || end === undefined) continue;
    if (end < start) {
      errors.push(`Edit ${index + 1}: end line ${end} is before start line ${start}`);
      continue;
    }
    const replacement = edit.op === "delete" ? [] : contentLines(edit.content ?? "");
    planned.push({ index, start, end, insert: false, lines: replacement });
  }
  for (let left = 0; left < planned.length; left += 1) {
    for (let right = left + 1; right < planned.length; right += 1) {
      const a = planned[left];
      const b = planned[right];
      if (a && b && conflicts(a, b)) {
        errors.push(`Edit ${b.index + 1} overlaps edit ${a.index + 1}; merge them into one edit`);
      }
    }
  }
  if (errors.length > 0) return { ok: false, error: `No changes applied.\n${errors.join("\n")}` };

  const position = (item: Planned): number => (item.insert ? item.start + 0.5 : item.start);
  for (const item of [...planned].sort((a, b) => position(b) - position(a))) {
    if (item.insert) {
      const target = lines[item.start - 1];
      if (!target || item.lines.length === 0) continue;
      const added: Line[] = item.lines.map((text) => ({ text, ending: fallback }));
      const last = added.at(-1);
      if (target.ending === "" && last) {
        target.ending = fallback;
        last.ending = "";
      }
      lines.splice(item.start, 0, ...added);
      continue;
    }
    const first = lines[item.start - 1];
    const tail = lines[item.end - 1];
    const ending = first?.ending || fallback;
    const added: Line[] = item.lines.map((text) => ({ text, ending }));
    const last = added.at(-1);
    if (last && tail) last.ending = tail.ending;
    lines.splice(item.start - 1, item.end - item.start + 1, ...added);
  }
  return {
    ok: true,
    body: lines.map((line) => line.text + line.ending).join(""),
    applied: planned.length,
  };
}
