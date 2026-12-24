import { homedir } from "node:os";
import type { z } from "zod";
import { type McpDraft, McpDraftSchema, type McpFieldSchema } from "../../../shared/mcp";
import type { McpServerConfig } from "../config";

export type Which = (command: string) => string | null;
export type DraftInput = z.input<typeof McpDraftSchema>;
export type FieldInput = z.input<typeof McpFieldSchema>;

/** Replaces every token in one pass: text that came from a replacement is never expanded again. */
export function substitute(text: string, pairs: ReadonlyArray<readonly [string, string]>): string {
  const [first, ...rest] = pairs;
  if (!first) return text;
  return text
    .split(first[0])
    .map((part) => substitute(part, rest))
    .join(first[1]);
}

/** The bodies of every `open ... }` in the text. */
export function braced(text: string, open: string): string[] {
  const bodies: string[] = [];
  for (let at = text.indexOf(open); at >= 0; at = text.indexOf(open, at + 1)) {
    const end = text.indexOf("}", at + open.length);
    if (end >= 0) bodies.push(text.slice(at + open.length, end));
  }
  return bodies;
}

export const tokenOf = (key: string): string => `\${${key}}`;

/** Adds a field and returns its key. The same definition is shared, another one gets a suffix. */
export function addField(fields: Map<string, FieldInput>, field: FieldInput): string {
  for (let index = 1; ; index += 1) {
    const key = index === 1 ? field.key : `${field.key}_${index}`;
    const present = fields.get(key);
    if (!present) {
      fields.set(key, { ...field, key });
      return key;
    }
    if (JSON.stringify({ ...present, key: field.key }) === JSON.stringify(field)) return key;
  }
}

function isIdChar(char: string): boolean {
  if (char === "-" || char === "_") return true;
  return (char >= "a" && char <= "z") || (char >= "0" && char <= "9");
}

export function draftId(name: string, taken: Iterable<string>): string {
  let id = "";
  let gap = false;
  for (const char of name) {
    const lower = char.toLowerCase();
    if (char.charCodeAt(0) < 128 && isIdChar(lower)) {
      if (gap && id && !id.endsWith("-")) id += "-";
      id += lower;
      gap = false;
    } else gap = true;
  }
  const trim = (value: string) => {
    let start = 0;
    let end = value.length;
    while (value[start] === "-") start += 1;
    while (end > start && value[end - 1] === "-") end -= 1;
    return value.slice(start, end);
  };
  const base = trim(trim(id).slice(0, 40)) || "server";
  const used = new Set(taken);
  let unique = base;
  for (let index = 2; used.has(unique); index += 1) unique = `${base}-${index}`;
  return unique;
}

export function expandHome(value: string): string {
  return value.startsWith("~/") ? `${homedir()}${value.slice(1)}` : value;
}

export function hostOf(url: string): string | undefined {
  try {
    return new URL(url).hostname || undefined;
  } catch {
    return undefined;
  }
}

/** Fills in what follows from the server and validates the draft. */
export function finishDraft(input: DraftInput, which: Which): McpDraft | null {
  const { missing: _, ...draft } = input;
  const server = draft.server;
  let missing: string | undefined;
  let publisher = draft.publisher;
  if (server.kind === "remote") publisher ??= hostOf(server.url)?.slice(0, 256);
  // A relative path or a placeholder cannot be looked up from here.
  else if (
    !["./", "../"].some((prefix) => server.command.startsWith(prefix)) &&
    !server.command.includes("${") &&
    !which(expandHome(server.command))
  )
    missing = server.command;
  const parsed = McpDraftSchema.safeParse({
    ...draft,
    ...(publisher ? { publisher } : {}),
    ...(missing ? { missing } : {}),
  });
  return parsed.success ? parsed.data : null;
}

export function fillDraft(draft: McpDraft, values: Record<string, string>): McpServerConfig {
  const resolved = draft.fields.map((field) => {
    const given = Object.hasOwn(values, field.key) ? values[field.key] : undefined;
    const value = given ?? field.value ?? "";
    if (!value && field.required) throw new Error(`Missing value: ${field.label}`);
    return { token: tokenOf(field.key), value, secret: field.secret };
  });
  const pairs = resolved.map(({ token, value }) => [token, value] as const);
  const dropped = (text: string) =>
    resolved.some(({ token, value }) => !value && text.includes(token));
  const fill = (text: string) => substitute(text, pairs);
  const secrets: string[] = [];
  const record = (source: Record<string, string>) =>
    Object.fromEntries(
      Object.entries(source)
        .filter(([, template]) => !dropped(template))
        .map(([name, template]) => {
          if (resolved.some((entry) => entry.secret && template.includes(entry.token)))
            secrets.push(name);
          return [name, fill(template)];
        }),
    );
  const common = () => ({
    enabled: true,
    timeoutMs: 60_000,
    name: draft.name,
    ...(draft.website ? { website: draft.website } : {}),
    ...(draft.iconSource ? { icon: draft.iconSource } : {}),
    ...(draft.description ? { description: draft.description } : {}),
    ...(secrets.length > 0 ? { secrets } : {}),
  });
  const server = draft.server;
  if (server.kind === "remote") {
    const encoded = resolved.map(({ token, value }) => [token, encodeURIComponent(value)] as const);
    // A value that starts the address is the origin itself and stays as written.
    const head = resolved.find((entry) => server.url.startsWith(entry.token));
    const url = head
      ? head.value + substitute(server.url.slice(head.token.length), encoded)
      : substitute(server.url, encoded);
    const headers = record(server.headers);
    return { url, headers, ...common() };
  }
  const args: string[] = [];
  for (const [index, arg] of server.args.entries()) {
    if (dropped(arg)) continue;
    const next = server.args[index + 1];
    // shortcut: a flag is taken as the name of the next argument; needs argument metadata in the draft to be exact.
    const names =
      next !== undefined &&
      dropped(next) &&
      !next.startsWith("-") &&
      arg.startsWith("-") &&
      !arg.includes("=") &&
      !arg.includes("${");
    if (!names) args.push(expandHome(fill(arg)));
  }
  const env = record(server.env);
  return {
    command: expandHome(fill(server.command)),
    args,
    env,
    ...(server.cwd && !dropped(server.cwd) ? { cwd: expandHome(fill(server.cwd)) } : {}),
    protocol: "auto",
    ...common(),
  };
}

export function sameServer(draft: McpDraft, config: McpServerConfig): boolean {
  const server = draft.server;
  const bare = (url: string) => (url.endsWith("/") ? url.slice(0, -1) : url);
  if (server.kind === "remote") return "url" in config && bare(config.url) === bare(server.url);
  if ("url" in config) return false;
  const filled = server.args.some((arg) =>
    draft.fields.some((field) => arg.includes(tokenOf(field.key))),
  );
  if (filled || expandHome(server.command) !== expandHome(config.command)) return false;
  return (
    JSON.stringify(server.args.map(expandHome)) === JSON.stringify(config.args.map(expandHome))
  );
}
