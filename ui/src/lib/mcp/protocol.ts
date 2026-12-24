import type {
  McpAccess,
  McpCatalog,
  McpDraft,
  McpEdit,
  McpFound,
  McpServerDetail,
} from "../../../../shared/mcp";

/** Commands about MCP servers between the window and the runtime. */
export type McpCommand =
  | { type: "mcp.detect"; requestId: string; text?: string; path?: string }
  | { type: "mcp.search"; requestId: string; query: string }
  | { type: "mcp.found"; requestId: string }
  | { type: "mcp.import"; requestId: string; app: McpFound[number]["app"]; ids: string[] }
  | { type: "mcp.add"; requestId: string; draft: McpDraft; values: Record<string, string> }
  | { type: "mcp.edit"; requestId: string; id: string; edit: McpEdit }
  | { type: "mcp.access"; requestId: string; id: string; tools: string[]; access: McpAccess }
  | { type: "mcp.reconnect"; requestId: string; id?: string }
  | {
      type:
        | "mcp.detail"
        | "mcp.remove"
        | "mcp.oauth.start"
        | "mcp.oauth.cancel"
        | "mcp.oauth.signout";
      requestId: string;
      id: string;
    }
  | { type: "mcp.resource"; requestId: string; server: string; uri: string }
  | {
      type: "mcp.prompt";
      requestId: string;
      server: string;
      name: string;
      args?: Record<string, string>;
    }
  | { type: "mcp.app.open" | "mcp.app.read"; requestId: string; server: string; uri: string }
  | { type: "mcp.app.call"; requestId: string; server: string; tool: string; args: unknown }
  | {
      type: "mcp.app.context";
      requestId: string;
      sessionId: string;
      callId: string;
      server: string;
      text: string;
    };

export interface McpResponse {
  mcp?: import("../settings/extension-types").McpStatus;
  mcpDrafts?: McpDraft[];
  mcpCatalog?: McpCatalog;
  mcpFound?: McpFound;
  mcpDetail?: McpServerDetail;
  mcpApp?: import("../../../../shared/mcp").McpApp;
  mcpResult?: unknown;
  mcpResource?: unknown;
  id?: string;
  ids?: string[];
  authorization?: {
    server: string;
    url?: string;
    state: "pending" | "authorized" | "error";
    error?: string;
  };
}
