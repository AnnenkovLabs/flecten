import type { McpDraft, McpEdit, McpField } from "../../../../shared/mcp";

export type Values = Record<string, string>;

export function fieldGroups(fields: McpField[]): {
  needed: McpField[];
  optional: McpField[];
  given: McpField[];
} {
  const given = fields.filter((field) => field.value);
  const empty = fields.filter((field) => !field.value);
  return {
    given,
    needed: empty.filter((f) => f.required),
    optional: empty.filter((f) => !f.required),
  };
}

export function initialValues(fields: McpField[]): Values {
  return Object.fromEntries(
    fields.map((field) => [field.key, field.value ?? (field.format === "boolean" ? "false" : "")]),
  );
}

export function complete(draft: McpDraft, values: Values): boolean {
  return draft.fields.every((field) => !field.required || Boolean(values[field.key]?.trim()));
}

/** A draft that can be connected with one click. */
export function oneClick(draft: McpDraft): boolean {
  return draft.server.kind === "remote" && draft.fields.length === 0 && !draft.missing;
}

/** Fills `${key}` marks. Undefined when a mark has no value, so the whole entry is left out. */
function fill(
  template: string,
  draft: McpDraft,
  values: Values,
  encode = false,
): string | undefined {
  let text = template;
  for (const field of draft.fields) {
    const mark = `\${${field.key}}`;
    if (!text.includes(mark)) continue;
    const value = values[field.key];
    if (!value) return undefined;
    text = text.split(mark).join(encode ? encodeURIComponent(value) : value);
  }
  return text;
}

/** What the person is about to connect to, with secrets hidden. */
export function draftTarget(
  draft: McpDraft,
  values: Values,
): { kind: "local" | "remote"; text: string } {
  const shown = Object.fromEntries(
    draft.fields.map((f) => [
      f.key,
      values[f.key] ? (f.secret ? "••••" : (values[f.key] as string)) : `<${f.label}>`,
    ]),
  );
  const show = (template: string) => fill(template, draft, shown) ?? template;
  if (draft.server.kind === "local")
    return {
      kind: "local",
      text: [draft.server.command, ...draft.server.args].map(show).join(" "),
    };
  const url = show(draft.server.url);
  return { kind: "remote", text: URL.canParse(url) ? new URL(url).host : url };
}

/** The changes that bring an already saved draft in line with the corrected values. */
export function draftEdit(draft: McpDraft, values: Values, name: string): McpEdit {
  const { server } = draft;
  const saved = server.kind === "remote" ? server.headers : server.env;
  const changed = Object.entries(saved)
    .filter(([, template]) => template.includes("${"))
    .map(([key, template]) => [key, fill(template, draft, values) ?? null] as const);
  const edit: McpEdit = {
    name,
    ...(changed.length ? { values: Object.fromEntries(changed) } : {}),
  };
  if (server.kind === "remote") {
    const url = fill(server.url, draft, values, true);
    return url && server.url.includes("${") ? { ...edit, url } : edit;
  }
  if (!server.args.some((arg) => arg.includes("${"))) return edit;
  return { ...edit, args: server.args.flatMap((arg) => fill(arg, draft, values) ?? []) };
}
