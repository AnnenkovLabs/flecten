import type { Tool } from "../tools/types";
import { mcpAppMeta } from "./app-meta";
import { callerFor } from "./caller";
import { createMcpCatalogTools } from "./catalog-tools";
import type { McpServerConfig } from "./config";
import { type McpConnection, type McpServerCatalogs, updateCatalogStatus } from "./connection";
import type { McpElicitationBroker } from "./elicitation";
import { createMcpTool, distinctToolName, mcpToolName } from "./tools";

/** Hidden from the model by the server's own choice of tools. */
export function toolExcluded(config: McpServerConfig, name: string): boolean {
  const allow = config.allowTools ?? [];
  return (allow.length > 0 && !allow.includes(name)) || (config.offTools?.includes(name) ?? false);
}

export function serverName(connection: McpConnection): string | undefined {
  return connection.config.name ?? connection.server?.title ?? connection.server?.name;
}

export interface McpExposure {
  tools: Tool[];
  instructions: Array<{ server: string; text: string }>;
  catalogs: McpServerCatalogs[];
}

/** Rewrites what the model sees, in place, from the current connections. */
export function exposeConnections(
  connections: readonly McpConnection[],
  broker: McpElicitationBroker,
  interactive: boolean,
  { tools, instructions, catalogs }: McpExposure,
): void {
  tools.length = 0;
  instructions.length = 0;
  catalogs.length = 0;
  const names = new Set<string>();

  for (const connection of connections) {
    const diagnostics: string[] = [];
    const allow = connection.config.allowTools ?? [];
    let exposed = 0;
    let filtered = 0;
    let off = 0;

    for (const loaded of connection.tools) {
      const { name: toolName, _meta } = loaded.definition;
      const usual = mcpToolName(connection.id, toolName);
      const name = names.has(usual) ? distinctToolName(usual, connection.id, toolName) : usual;
      names.add(name);
      loaded.name = name;
      if (toolExcluded(connection.config, toolName)) {
        if (allow.length > 0 && !allow.includes(toolName)) filtered += 1;
        else off += 1;
        continue;
      }
      if (!mcpAppMeta(_meta).model) continue;
      const tool = createMcpTool(
        connection.id,
        connection.config,
        callerFor(connection, loaded.definition, broker, interactive),
        loaded.definition,
        name,
        { readOnly: connection.config.readOnly === true, serverName: serverName(connection) },
      );
      if (tool === undefined) {
        diagnostics.push(`tool "${toolName}" has an invalid or oversized inputSchema; skipped`);
        continue;
      }
      tools.push(tool);
      exposed += 1;
    }

    if (filtered > 0) diagnostics.push(`allowTools excluded ${filtered} server tools`);
    if (off > 0) diagnostics.push(`${off} server tools are turned off`);

    if (connection.catalogs !== undefined) {
      const { resources, prompts, resourceItems, resourceTemplates, promptItems } =
        connection.catalogs;
      const surface = { resources, prompts, resourceItems, promptItems };
      for (const tool of createMcpCatalogTools(connection.id, connection.config, surface)) {
        if (names.has(tool.name)) {
          diagnostics.push(`tool name collision for "${tool.name}"; skipped`);
          continue;
        }
        tools.push(tool);
        names.add(tool.name);
        exposed += 1;
      }
      catalogs.push({
        server: connection.id,
        resources,
        prompts,
        resourceItems,
        resourceTemplates,
        promptItems,
      });
      updateCatalogStatus(connection);
    }

    const status = connection.status;
    status.tools = exposed;
    if (connection.available !== undefined) status.available = connection.available;
    if (connection.protocol !== undefined) status.protocol = connection.protocol;
    if (connection.config.readOnly === true) status.readOnly = true;
    else delete status.readOnly;
    if (diagnostics.length > 0) status.diagnostics = diagnostics;
    else delete status.diagnostics;
    if (connection.instructions !== undefined) {
      instructions.push({ server: connection.id, text: connection.instructions });
    }
  }
}
