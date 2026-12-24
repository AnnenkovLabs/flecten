import { z } from "zod";
import type { McpDraft } from "../../../shared/mcp";
import { registryDrafts } from "./server-json";
import { type DraftContext, serverDraft } from "./source";

const Scalar = z
  .union([z.string(), z.number(), z.boolean(), z.null()])
  .transform((value) => (value === null ? "" : String(value)));
const Values = z.record(z.string(), Scalar);
const Launch = z.object({
  path: z.string(),
  args: z.array(Scalar).optional(),
  env: Values.optional(),
});
const ServerSchema = z.object({
  name: z.string().optional().catch(undefined),
  description: z.string().optional().catch(undefined),
  /** Zed once nested the program in an object. */
  command: z.union([z.string(), Launch]).optional(),
  args: z.array(Scalar).optional(),
  env: Values.optional(),
  cwd: z.string().optional().catch(undefined),
  url: z.string().optional(),
  serverUrl: z.string().optional(),
  httpUrl: z.string().optional(),
  headers: Values.optional(),
  disabled: z.boolean().optional().catch(undefined),
  enabled: z.boolean().optional().catch(undefined),
});

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function pick(value: unknown, key: string): unknown {
  return isRecord(value) && Object.hasOwn(value, key) ? value[key] : undefined;
}

/** A JSON object with comments, also when its outer braces were left out. */
export function parseJson(text: string): Record<string, unknown> | undefined {
  for (const source of [text, `{${text}}`]) {
    try {
      const value: unknown = Bun.JSONC.parse(source);
      if (isRecord(value) && Object.keys(value).length > 0) return value;
    } catch {
      // Not JSON.
    }
  }
  return undefined;
}

function entryDraft(
  value: unknown,
  name: string | undefined,
  inputs: unknown,
  context: DraftContext,
): McpDraft[] {
  const parsed = ServerSchema.safeParse(value);
  if (!parsed.success) return [];
  const server = parsed.data;
  if (context.skipDisabled && (server.disabled === true || server.enabled === false)) return [];
  const launch = typeof server.command === "object" ? server.command : undefined;
  const draft = serverDraft(
    {
      name: name ?? server.name,
      description: server.description,
      url: server.url ?? server.serverUrl ?? server.httpUrl,
      headers: server.headers,
      command: typeof server.command === "string" ? server.command : launch?.path,
      args: server.args ?? launch?.args,
      env: server.env ?? launch?.env,
      cwd: server.cwd,
      inputs,
    },
    context,
  );
  return draft ? [draft] : [];
}

/** Drafts of a `name -> server` map. */
export function mapDrafts(map: unknown, inputs: unknown, context: DraftContext): McpDraft[] {
  if (!isRecord(map)) return [];
  return Object.entries(map).flatMap(([name, value]) => entryDraft(value, name, inputs, context));
}

/** Drafts of any of the known JSON shapes. `name` is used when a lone server has none. */
export function configDrafts(value: unknown, context: DraftContext, name?: string): McpDraft[] {
  if (!isRecord(value)) return [];
  const inputs = pick(value, "inputs");
  for (const key of ["mcpServers", "servers", "context_servers"]) {
    const map = pick(value, key);
    if (isRecord(map)) return mapDrafts(map, inputs, context);
  }
  const mcp = pick(value, "mcp");
  const nested = pick(mcp, "servers");
  if (isRecord(nested)) return mapDrafts(nested, pick(mcp, "inputs"), context);
  if (Array.isArray(value.packages) || Array.isArray(value.remotes))
    return registryDrafts(value, context.which);
  if (["command", "url", "serverUrl", "httpUrl"].some((key) => Object.hasOwn(value, key)))
    return entryDraft(
      { ...value, name: typeof value.name === "string" ? value.name : name },
      undefined,
      inputs,
      context,
    );
  return mapDrafts(value, inputs, context);
}
