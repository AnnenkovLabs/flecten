import type { Tool as McpTool } from "@modelcontextprotocol/client";
import type { LoadedTool, McpConnection } from "./connection";
import { httpToolCaller, type McpToolCaller } from "./tools";

function sdkCaller(connection: McpConnection, tool: McpTool): McpToolCaller {
  const toolDefinition = { ...tool };
  // A server's schema mismatch must not turn a completed mutation into a retryable failure.
  // The SDK still validates the MCP result envelope; inputs are checked before execution.
  delete toolDefinition.outputSchema;
  return {
    async callTool(name, args, options) {
      if (connection.sdk === undefined && connection.health !== undefined) {
        await connection.health.reconnect();
      }
      const client = connection.sdk;
      if (client === undefined) {
        throw new Error(`MCP server ${connection.id} is not connected`);
      }
      return client.callTool(
        { name, arguments: args, ...(options.meta ? { _meta: options.meta } : {}) },
        {
          signal: options.signal,
          timeout: options.timeoutMs,
          resetTimeoutOnProgress: true,
          ...(options.maxTotalTimeoutMs === undefined
            ? {}
            : { maxTotalTimeout: options.maxTotalTimeoutMs }),
          onprogress: () => {
            options.onProgress?.();
          },
          toolDefinition,
        },
      );
    },
  };
}

export function callerFor(connection: McpConnection, loaded: LoadedTool): McpToolCaller {
  if (loaded.sdk !== undefined) {
    return sdkCaller(connection, loaded.sdk);
  }
  if (connection.httpClient !== undefined) {
    const base = httpToolCaller(connection.httpClient);
    return {
      async callTool(name, args, options) {
        if (!connection.httpClient?.connected && connection.health !== undefined) {
          await connection.health.reconnect();
        }
        return base.callTool(name, args, options);
      },
    };
  }
  throw new Error(`MCP server ${connection.id} has no client`);
}
