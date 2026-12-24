import { McpResultDataSchema, type McpToolView } from "../../../../shared/mcp";
import { extensions } from "../settings/extensions.svelte";
import type { RunAction } from "../types";
import { keptUri } from "./app-store.svelte";

/** Who a call belongs to, in the words shown to people. */
export interface McpCall {
  server: string;
  serverName: string;
  /** Name inside the server. */
  tool: string;
  title: string;
  icon?: string | undefined;
  /** Address or command line of the server, for its logo. */
  address?: string | undefined;
  /** The tool as the connected server lists it now. */
  view?: McpToolView | undefined;
}

/** `name` is the one the model calls, `data` is what a finished call left behind. */
export function mcpCall(name: string, data?: unknown): McpCall | undefined {
  const done = McpResultDataSchema.safeParse(data);
  const servers = extensions.mcp?.servers ?? [];
  if (done.success) {
    const server = servers.find((entry) => entry.id === done.data.server);
    const view = server?.tools.find((tool) => tool.name === done.data.tool);
    return {
      server: done.data.server,
      serverName: done.data.serverName ?? server?.name ?? done.data.server,
      tool: done.data.tool,
      title: done.data.title ?? view?.title ?? done.data.tool,
      icon: server?.icon,
      address: server?.target,
      view,
    };
  }
  for (const server of servers) {
    const view = server.tools.find((tool) => tool.id === name);
    if (view)
      return {
        server: server.id,
        serverName: server.name,
        tool: view.name,
        title: view.title,
        icon: server.icon,
        address: server.target,
        view,
      };
  }
  return undefined;
}

export const mcpLabel = (call: McpCall): string => `${call.title} · ${call.serverName}`;

/** The widget of a call: kept with its result, else the one its tool has now, so it shows while the call runs. */
export function widgetUri(action: RunAction): string | undefined {
  if (!action.tool) return undefined;
  const data = McpResultDataSchema.safeParse(action.detail?.resultData).data;
  const own = data?.app?.uri ?? keptUri(action.id);
  if (own) return own;
  // A call that ended without a result of its own never reached the server: nothing to show.
  const reached = !action.state || action.state === "queued" || action.state === "succeeded";
  return reached ? mcpCall(action.tool, data)?.view?.app : undefined;
}
