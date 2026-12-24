import { z } from "zod";
import type { McpDraft } from "../../../shared/mcp";
import { isRecord, pick } from "./config-json";
import { tokenOf } from "./draft";
import { type DraftContext, serverDraft } from "./source";

const Values = z.record(z.string(), z.string());
const CodexServer = z.object({
  command: z.string().optional(),
  args: z.array(z.string()).optional(),
  env: Values.optional(),
  cwd: z.string().optional(),
  url: z.string().optional(),
  bearer_token_env_var: z.string().optional(),
  http_headers: Values.optional(),
  env_http_headers: Values.optional(),
  enabled: z.boolean().optional(),
});

/** Drafts of a Codex `config.toml`, or undefined when the text is not one. */
export function tomlDrafts(text: string, context: DraftContext): McpDraft[] | undefined {
  let value: unknown;
  try {
    value = Bun.TOML.parse(text);
  } catch {
    return undefined;
  }
  const servers = pick(value, "mcp_servers");
  if (!isRecord(servers)) return undefined;
  return Object.entries(servers).flatMap(([name, entry]) => {
    const parsed = CodexServer.safeParse(entry);
    if (!parsed.success || (context.skipDisabled && parsed.data.enabled === false)) return [];
    const server = parsed.data;
    const headers = { ...server.http_headers };
    for (const [header, variable] of Object.entries(server.env_http_headers ?? {}))
      headers[header] = tokenOf(variable);
    if (server.bearer_token_env_var)
      headers.Authorization = `Bearer ${tokenOf(server.bearer_token_env_var)}`;
    const draft = serverDraft({ ...server, name, headers }, context);
    return draft ? [draft] : [];
  });
}
