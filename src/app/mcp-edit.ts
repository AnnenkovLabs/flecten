import type { McpEdit, McpServerDetail } from "../../shared/mcp";
import { mcpDestination } from "../config/mcp-secrets";
import { type HarnessConfig, McpServerConfigSchema } from "../config/schema";
import { MCP_REDIRECT } from "../mcp/oauth-client";

type Server = HarnessConfig["mcp"]["servers"][string];

export function serverDetail(id: string, server: Server): McpServerDetail {
  const common = { id, timeoutMs: server.timeoutMs };
  if (!("url" in server))
    return {
      ...common,
      command: server.command,
      args: server.args,
      ...(server.cwd ? { cwd: server.cwd } : {}),
      values: Object.keys(server.env),
    };
  return {
    ...common,
    url: server.url,
    ...(server.oauth?.clientId ? { clientId: server.oauth.clientId } : {}),
    clientSecret: Boolean(server.oauth?.clientSecret),
    redirect: MCP_REDIRECT,
    values: Object.keys(server.headers),
  };
}

/** True when the edit moves the server to another app of its sign-in service. */
export function changesSignInApp(server: Server, edit: McpEdit): boolean {
  if (!("url" in server)) return false;
  return (
    (edit.clientId !== undefined && edit.clientId !== (server.oauth?.clientId ?? "")) ||
    (edit.clientSecret !== undefined && edit.clientSecret !== (server.oauth?.clientSecret ?? null))
  );
}

function editOauth(server: Server, edit: McpEdit): void {
  if (!("url" in server)) return;
  if (edit.clientId === undefined && edit.clientSecret === undefined) return;
  const oauth = { ...(server.oauth ?? { scopes: [] }) };
  if (edit.clientId !== undefined) {
    if (edit.clientId) oauth.clientId = edit.clientId;
    else {
      delete oauth.clientId;
      delete oauth.clientSecret;
    }
  }
  if (edit.clientSecret === null) delete oauth.clientSecret;
  else if (edit.clientSecret !== undefined) {
    if (!oauth.clientId) throw new Error("A client secret needs a client id.");
    oauth.clientSecret = edit.clientSecret;
  }
  if (oauth.clientId || oauth.scopes.length) server.oauth = oauth;
  else delete server.oauth;
}

/** The server with the edit applied, validated. Values not named in the edit stay. */
export function editServer(saved: Server, edit: McpEdit): Server {
  const server = structuredClone(saved);
  const before = mcpDestination(server);
  if ("url" in server) {
    if (edit.url !== undefined) server.url = edit.url;
  } else {
    if (edit.command !== undefined) server.command = edit.command;
    if (edit.args !== undefined) server.args = edit.args;
    if (edit.cwd !== undefined) {
      if (edit.cwd) server.cwd = edit.cwd;
      else delete server.cwd;
    }
  }
  if (edit.name !== undefined) {
    if (edit.name) server.name = edit.name;
    else delete server.name;
  }
  if (edit.enabled !== undefined) server.enabled = edit.enabled;
  if (edit.readOnly !== undefined) server.readOnly = edit.readOnly;
  if (edit.timeoutMs !== undefined) server.timeoutMs = edit.timeoutMs;

  const record = "url" in server ? server.headers : server.env;
  const secrets = new Set(server.secrets ?? []);
  // A new address or command does not receive the old keys.
  if (mcpDestination(server) !== before) {
    for (const name of secrets) {
      delete record[name];
      secrets.delete(name);
    }
    if ("url" in server) delete server.oauth?.clientSecret;
  }
  for (const [name, value] of Object.entries(edit.values ?? {})) {
    // Header names ignore case.
    if ("url" in server)
      for (const known of Object.keys(record))
        if (known.toLowerCase() === name.toLowerCase() && known !== name) {
          delete record[known];
          secrets.delete(known);
        }
    if (value === null) {
      delete record[name];
      secrets.delete(name);
    } else {
      record[name] = value;
      secrets.add(name);
    }
  }
  if (secrets.size) server.secrets = [...secrets];
  else delete server.secrets;
  editOauth(server, edit);
  return McpServerConfigSchema.parse(server);
}
