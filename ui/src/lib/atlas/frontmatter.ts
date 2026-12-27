import { type AtlasFrontmatter, AtlasFrontmatterSchema } from "../../../../shared/atlas";

export function newline(text: string) {
  return text[text.indexOf("\n") - 1] === "\r" ? "\r\n" : "\n";
}

export function splitPage(source: string) {
  // Some editors put a byte order mark before the header.
  const text = source.charCodeAt(0) === 0xfeff ? source.slice(1) : source;
  const eol = newline(text);
  if (text.startsWith(`---${eol}`)) {
    let pos = 3 + eol.length;
    while (pos < text.length) {
      const end = text.indexOf("\n", pos);
      const next = end < 0 ? text.length : end + 1;
      if (text.slice(pos, next).trimEnd() === "---") {
        return { header: text.slice(0, next), body: text.slice(next), end: pos };
      }
      pos = next;
    }
  }
  return { header: "", body: text, end: 0 };
}

function scalar(raw: string): string {
  const value = raw.trim();
  if (value.startsWith('"')) {
    try {
      const parsed: unknown = JSON.parse(value);
      if (typeof parsed === "string") return parsed;
    } catch {
      return value;
    }
  }
  if (value.startsWith("'") && value.endsWith("'")) return value.slice(1, -1).replaceAll("''", "'");
  return value;
}

function list(raw: string) {
  const items: string[] = [];
  let quote = "",
    start = 0;
  for (let i = 0; i <= raw.length; i++) {
    const c = raw[i];
    if (quote) {
      if (c === "\\" && quote === '"') i++;
      else if (c === quote) quote = "";
    } else if (c === "'" || c === '"') quote = c;
    else if (c === "," || c === undefined) {
      const item = raw.slice(start, i).trim();
      if (item) items.push(scalar(item));
      start = i + 1;
    }
  }
  return items;
}

// ponytail: Atlas uses scalar fields and string lists. Use a YAML CST for arbitrary nested fields.
function fields(header: string) {
  const lines = header.split("\n");
  const fields = new Map<string, { start: number; end: number; value: string | string[] }>();
  let start = (lines[0]?.length ?? 0) + 1;
  for (let i = 1; i < lines.length; i++) {
    const line = lines[i] ?? "";
    const at = line.indexOf(":");
    const next = start + line.length + 1;
    if (at > 0 && line.trimStart() === line && !line.startsWith("#")) {
      const key = scalar(line.slice(0, at));
      const raw = line.slice(at + 1).trim();
      let end = next;
      const values: string[] = [];
      if (!raw) {
        while (lines[i + 1]?.trimStart().startsWith("- ")) {
          const row = lines[++i] ?? "";
          end += row.length + 1;
          values.push(scalar(row.trimStart().slice(2)));
        }
      }
      const value = values.length
        ? values
        : raw.startsWith("[") && raw.endsWith("]")
          ? list(raw.slice(1, -1))
          : scalar(raw);
      fields.set(key, { start, end, value });
      start = end;
    } else start = next;
  }
  return fields;
}

export function properties(header: string, title: string): AtlasFrontmatter {
  const data: Record<string, unknown> = { title, created: "", updated: "" };
  const values = fields(header);
  for (const [key, schema] of Object.entries(AtlasFrontmatterSchema.shape)) {
    const field = values.get(key);
    if (!field) continue;
    const parsed = schema.safeParse(field.value);
    if (parsed.success) data[key] = parsed.data;
  }
  return AtlasFrontmatterSchema.parse(data);
}

export function newPage(title: string, type: AtlasFrontmatter["type"], eol = "\n") {
  const now = new Date().toISOString();
  return [
    "---",
    `title: ${JSON.stringify(title)}`,
    `type: ${type}`,
    "author: user",
    `created: ${now}`,
    `updated: ${now}`,
    "---",
    "",
  ].join(eol);
}

export function setField(text: string, title: string, key: string, value: string | string[]) {
  const eol = newline(text);
  const { header, body, end } = splitPage(text);
  if (!header) return setField(newPage(title, "page", eol) + body, title, key, value);
  const field = fields(header).get(key);
  const line = value.length ? `${key}: ${JSON.stringify(value)}${eol}` : "";
  return header.slice(0, field?.start ?? end) + line + header.slice(field?.end ?? end) + body;
}
