import { productEnv } from "../../shared/environment.cjs";
import type { McpApp } from "../../shared/mcp";
import type { HarnessConfig } from "../config/schema";
import { readAppCopy, saveAppCopy } from "../mcp/app-copies";
import { callMcpAppTool, readMcpApp, readMcpResource } from "../mcp/app-resource";
import { toolExcluded } from "../mcp/exposure";
import { ruleAccess } from "../mcp/view";
import { projectPaths } from "../store/paths";
import type { ExtensionRuntime } from "./extension-runtime";

/** Where MCP bundles and saved widget pages live. */
export function mcpDataFolder(cwd: string): string {
  return productEnv("PROFILE")?.trim() || projectPaths(cwd).flecten;
}

export function mcpWidgets({
  cwd,
  config,
  extensions,
}: {
  cwd: string;
  config(): HarnessConfig;
  extensions: ExtensionRuntime;
}) {
  const connection = (server: string) => {
    const found = extensions.connection(server);
    if (!found) throw new Error(`MCP server ${server} is not connected`);
    return found;
  };
  return {
    async open(server: string, uri: string): Promise<McpApp> {
      const folder = mcpDataFolder(cwd);
      const found = extensions.connection(server);
      if (found?.sdk) {
        const app = { ...(await readMcpApp(found, uri)), saved: false };
        await saveAppCopy(folder, server, uri, app);
        return app;
      }
      const copy = await readAppCopy(folder, server, uri);
      if (!copy) throw new Error(`MCP server ${server} is not connected`);
      return { ...copy, saved: true };
    },
    async call(server: string, tool: string, args: unknown) {
      const target = connection(server);
      const id = target.tools.find((entry) => entry.definition.name === tool)?.name;
      if (
        toolExcluded(target.config, tool) ||
        (id && ruleAccess(config().permissions?.rules ?? [], id) === "off")
      )
        throw new Error("This tool is turned off");
      return callMcpAppTool(target, tool, args);
    },
    read: (server: string, uri: string) => readMcpResource(connection(server), uri),
    context(sessionId: string, callId: string, server: string, text: string): void {
      extensions.contexts.set(sessionId, callId, server, text);
    },
  };
}
