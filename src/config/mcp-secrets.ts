import { createHash } from "node:crypto";
import { z } from "zod";
import type { HarnessConfig } from "./schema";

/** Saved values of MCP servers live next to the other keys, never in the settings file. */
type Server = HarnessConfig["mcp"]["servers"][string];

const Stored = z.object({
  version: z.literal(1),
  destination: z.string(),
  values: z.record(z.string(), z.string()),
  clientSecret: z.string().optional(),
});

export const mcpSecretName = (id: string): string => `mcp-server.${id}`;

/** Where the values are sent: a changed address or command must not receive an old key. */
export function mcpDestination(server: Server): string {
  return JSON.stringify(
    "url" in server ? [server.url] : [server.command, server.args, server.cwd ?? ""],
  );
}

const bound = (server: Server) => createHash("sha256").update(mcpDestination(server)).digest("hex");
const slot = (server: Server) => ("url" in server ? server.headers : server.env);

export function hasMcpSecrets(server: Server): boolean {
  return Boolean(server.secrets?.length || ("url" in server && server.oauth?.clientId));
}

/** Takes the secret values out of a server that is about to be written; returns what to store. */
export function takeMcpSecrets(server: Server): string | undefined {
  const record = slot(server);
  const values: Record<string, string> = {};
  for (const name of server.secrets ?? []) {
    const value = record[name];
    if (value === undefined) continue;
    values[name] = value;
    delete record[name];
  }
  const clientSecret = "url" in server ? server.oauth?.clientSecret : undefined;
  if ("url" in server) delete server.oauth?.clientSecret;
  if (Object.keys(values).length === 0 && clientSecret === undefined) return undefined;
  return JSON.stringify({ version: 1, destination: bound(server), values, clientSecret });
}

export function restoreMcpSecrets(server: Server, stored: string | undefined): void {
  if (!stored) return;
  let parsed: unknown;
  try {
    parsed = JSON.parse(stored);
  } catch {
    return;
  }
  const saved = Stored.safeParse(parsed);
  if (!saved.success || saved.data.destination !== bound(server)) return;
  const record = slot(server);
  for (const name of server.secrets ?? []) {
    const value = saved.data.values[name];
    if (value !== undefined) record[name] ??= value;
  }
  if ("url" in server && server.oauth && saved.data.clientSecret)
    server.oauth.clientSecret ??= saved.data.clientSecret;
}
