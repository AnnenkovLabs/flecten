import type { McpDraft } from "../../../shared/mcp";
import { parseShell } from "../../security/shell-lexer";
import { configDrafts, isRecord, parseJson } from "./config-json";
import { type DraftContext, type ServerSource, serverDraft } from "./source";

const CURSOR_LINKS = new Set([
  "cursor://anysphere.cursor-deeplink/mcp/install",
  "lmstudio://add_mcp",
  "https://cursor.com/install-mcp",
  "https://cursor.com/en/install-mcp",
]);
const VSCODE_HOSTS = new Set(["vscode.dev", "insiders.vscode.dev"]);

const one = (source: ServerSource, context: DraftContext): McpDraft[] => {
  const draft = serverDraft(source, context);
  return draft ? [draft] : [];
};

function decodeBase64(value: string): Record<string, unknown> | undefined {
  // A `+` that was not percent-encoded arrives as a space.
  return parseJson(Buffer.from(value.split(" ").join("+"), "base64").toString("utf8"));
}

/** Cursor allows the whole line in `command`. */
function splitCommand(config: Record<string, unknown>): Record<string, unknown> {
  if (typeof config.command !== "string" || config.args !== undefined) return config;
  const { commands, complete } = parseShell(config.command);
  const words = commands[0]?.argv.map((word) => word.value) ?? [];
  if (!complete || commands.length !== 1 || words.length < 2) return config;
  return { ...config, command: words[0], args: words.slice(1) };
}

function goose(params: URLSearchParams, context: DraftContext): McpDraft[] {
  const name = params.get("name") || params.get("id") || undefined;
  const description = params.get("description") ?? undefined;
  if (params.get("type") === "streamable_http")
    return one({ name, description, url: params.get("url") ?? undefined }, context);
  const env: Record<string, string> = {};
  const notes: Record<string, string> = {};
  for (const entry of params.getAll("env")) {
    const [key = "", ...rest] = entry.split("=");
    if (!key) continue;
    env[key] = "";
    notes[key] = rest.join("=");
  }
  const command = params.get("cmd") ?? undefined;
  return one({ name, description, command, args: params.getAll("arg"), env, notes }, context);
}

/** Drafts of an install link, or undefined when the text is not one. */
export function linkDrafts(text: string, context: DraftContext): McpDraft[] | undefined {
  let link: URL;
  try {
    link = new URL(text);
  } catch {
    return undefined;
  }
  const params = link.searchParams;
  const name = params.get("name") || undefined;
  if (CURSOR_LINKS.has(`${link.protocol}//${link.host}${link.pathname}`)) {
    const config = decodeBase64(params.get("config") ?? "");
    return config ? configDrafts(splitCommand(config), context, name) : [];
  }
  if (
    (["vscode:", "vscode-insiders:"].includes(link.protocol) && link.pathname === "mcp/install") ||
    (link.protocol === "https:" &&
      VSCODE_HOSTS.has(link.host) &&
      link.pathname === "/redirect/mcp/install")
  ) {
    if (link.protocol !== "https:")
      return configDrafts(parseJson(decodeURIComponent(link.search.slice(1))), context);
    const config = parseJson(params.get("config") ?? "");
    const inputs: unknown = JSON.parse(params.get("inputs") || "[]");
    return isRecord(config) ? configDrafts({ inputs, ...config }, context, name) : [];
  }
  if (link.protocol === "flecten:" && link.host === "mcp" && link.pathname === "/add") {
    const config = params.get("config");
    if (config === null) return one({ name, url: params.get("url") ?? undefined }, context);
    return configDrafts(decodeBase64(config), context, name);
  }
  if (link.protocol === "goose:" && link.host === "extension") return goose(params, context);
  return undefined;
}
