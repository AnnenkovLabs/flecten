import type { Client } from "@modelcontextprotocol/client";
import type { McpNotification, McpRequestClient, McpRequestOptions } from "./http";

const CATALOG_NOTIFICATIONS = [
  "notifications/resources/list_changed",
  "notifications/prompts/list_changed",
] as const;

function sdkOptions(
  options: McpRequestOptions | undefined,
  defaultTimeoutMs: number | undefined,
): {
  signal?: AbortSignal;
  timeout?: number;
} {
  const timeout = options?.timeoutMs ?? defaultTimeoutMs;
  return {
    ...(options?.signal === undefined ? {} : { signal: options.signal }),
    ...(timeout === undefined ? {} : { timeout }),
  };
}

export function sdkRequestClient(client: Client, defaultTimeoutMs?: number): McpRequestClient {
  const handlers = new Set<(notification: McpNotification) => void>();
  let installed = false;

  const install = (): void => {
    if (installed) return;
    installed = true;
    for (const method of CATALOG_NOTIFICATIONS) {
      client.setNotificationHandler(method, (notification) => {
        for (const handler of handlers) {
          handler({ method: notification.method, params: notification.params });
        }
      });
    }
  };

  const uninstall = (): void => {
    if (!installed) return;
    installed = false;
    for (const method of CATALOG_NOTIFICATIONS) client.removeNotificationHandler(method);
  };

  return {
    async request<T = unknown>(
      method: string,
      params?: unknown,
      options?: McpRequestOptions,
    ): Promise<T> {
      const requestOptions = sdkOptions(options, defaultTimeoutMs);
      switch (method) {
        case "resources/list":
          return (await client.listResources(
            params as { cursor?: string } | undefined,
            requestOptions,
          )) as T;
        case "resources/templates/list":
          return (await client.listResourceTemplates(
            params as { cursor?: string } | undefined,
            requestOptions,
          )) as T;
        case "resources/read":
          return (await client.readResource(params as { uri: string }, requestOptions)) as T;
        case "prompts/list":
          return (await client.listPrompts(
            params as { cursor?: string } | undefined,
            requestOptions,
          )) as T;
        case "prompts/get":
          return (await client.getPrompt(
            params as { name: string; arguments?: Record<string, string> },
            requestOptions,
          )) as T;
        default:
          throw new Error(`MCP SDK catalog adapter does not support ${method}`);
      }
    },
    onNotification(handler: (notification: McpNotification) => void): () => void {
      handlers.add(handler);
      install();
      return () => {
        handlers.delete(handler);
        if (handlers.size === 0) uninstall();
      };
    },
  };
}
