import { stat } from "node:fs/promises";
import { basename, dirname } from "node:path";
import { z } from "zod";
import { type AtlasFrontmatter, AtlasFrontmatterSchema } from "../../shared/atlas";

const Mapping = z.record(z.string(), z.unknown());

export function splitPage(text: string) {
  const eol = text.startsWith("---\r\n") ? "\r\n" : "\n";
  if (!text.startsWith(`---${eol}`))
    return { fields: Mapping.parse({}), yaml: "", eol, body: text };
  const start = 3 + eol.length;
  let end = start;
  while (end < text.length) {
    const lf = text.indexOf("\n", end);
    const line = text.slice(end, lf === -1 ? undefined : lf).trimEnd();
    if (line === "---") {
      const yaml = text.slice(start, end);
      const fields = Mapping.parse(Bun.YAML.parse(yaml) ?? {});
      return { fields, yaml, eol, body: lf === -1 ? "" : text.slice(lf + 1) };
    }
    if (lf === -1) break;
    end = lf + 1;
  }
  throw new Error("Unclosed Atlas frontmatter");
}

/** Pages come from any editor, so a missing or invalid field falls back to the file itself. */
export async function filePage(path: string, file: string, text: string) {
  let page: { fields: Record<string, unknown>; body: string } = { fields: {}, body: text };
  let valid = true;
  try {
    page = splitPage(text);
  } catch {
    valid = false;
  }
  const { birthtime, mtime } = await stat(file);
  const defaults: Record<string, unknown> = {
    title: basename(path, ".md"),
    created: birthtime.toISOString(),
    updated: mtime.toISOString(),
  };
  if (dirname(path) === "flamewake") defaults.type = "note";
  const fields: Record<string, unknown> = { ...defaults, ...page.fields };
  for (const [key, schema] of Object.entries(AtlasFrontmatterSchema.shape)) {
    if (schema.safeParse(fields[key]).success) continue;
    valid = false;
    fields[key] = defaults[key];
  }
  return { meta: AtlasFrontmatterSchema.parse(fields), body: page.body, valid };
}

// Splice only the managed top-level fields. Preserve comments, spelling and line endings elsewhere.
function patch(yaml: string, eol: string, changes: Record<string, unknown>) {
  const pending = new Map(Object.entries(changes));
  let output = "";
  let replacing = false;
  for (const line of yaml.split(eol).slice(0, -1)) {
    const trimmed = line.trimStart();
    if (trimmed && !trimmed.startsWith("#") && trimmed === line && !line.startsWith("- ")) {
      const colon = line.indexOf(":");
      const key = colon > 0 ? line.slice(0, colon).trimEnd() : "";
      const name = pending.has(key)
        ? key
        : [...pending.keys()].find((field) => key === `"${field}"` || key === `'${field}'`);
      replacing = name !== undefined;
      if (name !== undefined) {
        output += `${key}: ${Bun.YAML.stringify(pending.get(name))}${eol}`;
        pending.delete(name);
      }
    }
    if (!replacing || !trimmed || trimmed.startsWith("#")) output += line + eol;
  }
  for (const [key, value] of pending) output += `${key}: ${Bun.YAML.stringify(value)}${eol}`;
  return output;
}

export function writePage(
  path: string,
  text: string,
  author: AtlasFrontmatter["author"],
  previous?: AtlasFrontmatter,
  edits: { sessions?: string[]; body?: string } = {},
) {
  const { fields, yaml, body, eol } = splitPage(text);
  const now = new Date().toISOString();
  const changes: Record<string, unknown> = { updated: now };
  if (!("title" in fields)) changes.title = previous?.title ?? basename(path, ".md");
  if (!previous || fields.author !== previous.author) changes.author = previous?.author ?? author;
  if (!previous || fields.created !== previous.created) changes.created = previous?.created ?? now;
  if (edits.sessions) changes.sessions = edits.sessions;
  const result = `---${eol}${patch(yaml, eol, changes)}---${eol}${edits.body ?? body}`;
  AtlasFrontmatterSchema.parse(splitPage(result).fields);
  return result;
}
