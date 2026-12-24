import { MIMEType } from "node:util";
import type { CallToolResult, ReadResourceResult } from "@modelcontextprotocol/client";
import { MAX_MCP_APP_HTML, MCP_APP_MIME, type McpApp, McpAppMetaSchema } from "../../shared/mcp";
import { mcpAppMeta } from "./app-meta";
import type { McpConnection } from "./connection";
import { callFailed } from "./sdk-connection";
import { invalidInput } from "./tools";

const APP_CALL_MS = 60_000;

function isAppPage(mimeType: string | undefined): boolean {
  if (!mimeType) return false;
  try {
    const wanted = new MIMEType(MCP_APP_MIME);
    const given = new MIMEType(mimeType);
    return (
      given.essence === wanted.essence &&
      given.params.get("profile") === wanted.params.get("profile")
    );
  } catch {
    return false;
  }
}

function connected(connection: McpConnection) {
  if (!connection.sdk) throw new Error(`MCP server ${connection.id} is not connected`);
  return connection.sdk;
}

export async function readMcpResource(
  connection: McpConnection,
  uri: string,
): Promise<ReadResourceResult> {
  const client = connected(connection);
  return client.readResource({ uri }, { timeout: connection.config.timeoutMs });
}

/** The page of a widget, read once per connection. */
export async function readMcpApp(
  connection: McpConnection,
  uri: string,
): Promise<Omit<McpApp, "saved">> {
  if (!uri.startsWith("ui://")) throw new Error("A widget address starts with ui://");
  const kept = connection.apps?.get(uri);
  if (kept) return kept;
  const { contents } = await readMcpResource(connection, uri);
  const content = contents.find((entry) => entry.uri === uri) ?? contents[0];
  if (!content || !isAppPage(content.mimeType))
    throw new Error("The resource is not an MCP app page");
  const html =
    "text" in content ? content.text : Buffer.from(content.blob, "base64").toString("utf8");
  if (html.length > MAX_MCP_APP_HTML) throw new Error("The MCP app page is too large");
  // Servers may describe the page on the listing instead of on the content.
  const meta =
    content._meta?.ui ??
    (
      await connected(connection)
        .listResources(undefined, { timeout: connection.config.timeoutMs })
        .catch(() => undefined)
    )?.resources.find((entry) => entry.uri === uri)?._meta?.ui;
  const parsed = McpAppMetaSchema.safeParse(meta ?? {});
  const app = { html, ...(parsed.success ? parsed.data : {}) };
  connection.apps ??= new Map();
  connection.apps.set(uri, app);
  return app;
}

/** A widget calls a tool of its own server. */
export async function callMcpAppTool(
  connection: McpConnection,
  name: string,
  args: unknown,
): Promise<CallToolResult> {
  const definition = connection.tools.find((entry) => entry.definition.name === name)?.definition;
  if (!definition || !mcpAppMeta(definition._meta).app)
    throw new Error("This widget cannot call that tool");
  const problem = invalidInput(definition, args);
  if (problem) throw new Error(problem);
  const client = connected(connection);
  const { outputSchema: _ignored, ...toolDefinition } = definition;
  try {
    return await client.callTool(
      { name, arguments: args as Record<string, unknown> },
      { timeout: APP_CALL_MS, maxTotalTimeout: APP_CALL_MS, toolDefinition },
    );
  } catch (error) {
    callFailed(connection, client, error);
    throw error;
  }
}
