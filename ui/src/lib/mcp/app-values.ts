/** Arguments and results of MCP calls as something a person reads. */

export interface ValueRow {
  label: string;
  text: string;
  /** Objects and long text stand in a wrapping block of their own. */
  block: boolean;
}

export type Structured =
  | { kind: "rows"; rows: ValueRow[] }
  | { kind: "table"; title: string; columns: string[]; rows: string[][]; more: number };

const LONG = 80;
export const TABLE_ROWS = 50;
export const CONTEXT_CHARS = 8000;

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isPlain = (value: unknown) => value === null || typeof value !== "object";
const isFlat = (value: unknown): value is Record<string, unknown> =>
  isObject(value) && Object.values(value).every(isPlain);

function show(value: unknown): string {
  if (typeof value === "string") return value;
  if (value === undefined) return "";
  if (Array.isArray(value) && value.every(isPlain)) return value.map(String).join(", ");
  return isPlain(value) ? String(value) : JSON.stringify(value, null, 2);
}

export function valueRow(label: string, value: unknown): ValueRow {
  const text = show(value);
  return { label, text, block: text.length > LONG || text.includes("\n") };
}

export function valueRows(value: unknown): ValueRow[] {
  return isObject(value) ? Object.entries(value).map(([key, item]) => valueRow(key, item)) : [];
}

function table(title: string, list: unknown[]): Structured | undefined {
  if (list.length === 0 || !list.every(isFlat)) return undefined;
  const columns = [...new Set(list.slice(0, TABLE_ROWS).flatMap((row) => Object.keys(row)))];
  if (columns.length === 0) return undefined;
  return {
    kind: "table",
    title,
    columns,
    rows: list.slice(0, TABLE_ROWS).map((row) => columns.map((column) => show(row[column]))),
    more: Math.max(0, list.length - TABLE_ROWS),
  };
}

/** A flat object or a list of flat objects; anything deeper stays in the technical details. */
export function structuredView(value: unknown): Structured | undefined {
  if (Array.isArray(value)) return table("", value);
  if (!isObject(value)) return undefined;
  if (isFlat(value)) {
    const rows = valueRows(value);
    return rows.length ? { kind: "rows", rows } : undefined;
  }
  // `structuredContent` is an object, so servers wrap their lists in one property.
  const [only, ...rest] = Object.entries(value);
  return only && rest.length === 0 && Array.isArray(only[1]) ? table(only[0], only[1]) : undefined;
}

export function blockText(content: unknown): string {
  if (!Array.isArray(content)) return "";
  return content
    .flatMap((block) =>
      isObject(block) && block.type === "text" && typeof block.text === "string"
        ? [block.text]
        : [],
    )
    .join("\n\n");
}

/** What a finished call returned, split into prose and data. */
export function readResult(output: string, structured: unknown) {
  // The runtime repeats data that has no text of its own under this heading.
  const echo = `Structured result:\n${JSON.stringify(structured, null, 2)}`;
  const text =
    structured !== undefined && output.endsWith(echo) ? output.slice(0, -echo.length) : output;
  if (structured !== undefined) return { text: text.trim(), data: structured };
  try {
    const parsed: unknown = JSON.parse(text);
    if (typeof parsed === "object" && parsed !== null) return { text: "", data: parsed };
  } catch {
    // Ordinary text.
  }
  return { text: text.trim(), data: undefined };
}

/** What a widget tells the model: its text, then its data as fenced JSON. */
export function contextText(content: unknown, structured: unknown): string {
  const data =
    structured === undefined ? "" : `\`\`\`json\n${JSON.stringify(structured, null, 2)}\n\`\`\``;
  return [blockText(content), data].filter(Boolean).join("\n\n").slice(0, CONTEXT_CHARS);
}

/** Only addresses that are encrypted or stay on this computer are opened. */
export function safeUrl(raw: string): URL | undefined {
  if (!URL.canParse(raw)) return undefined;
  const url = new URL(raw);
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname);
  if (url.username || url.password) return undefined;
  return url.protocol === "https:" || (url.protocol === "http:" && local) ? url : undefined;
}
