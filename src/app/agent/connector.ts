import { z } from "zod";
import resourceList from "../../../prompts/agent-tools/connector_list_resources.md" with {
  type: "text",
};
import connectorReconnect from "../../../prompts/agent-tools/connector_reconnect.md" with {
  type: "text",
};
import connectorSignIn from "../../../prompts/agent-tools/connector_sign_in.md" with {
  type: "text",
};
import connectorStatus from "../../../prompts/agent-tools/connector_status.md" with {
  type: "text",
};
import type { ToolResult } from "../../core/types";
import type { McpServerStatus } from "../../mcp/connection";
import type { McpAuthorization } from "../../mcp/oauth-client";
import type { McpResource } from "../../mcp/resources";
import { mcpToolName } from "../../mcp/tools";
import { defineTool, type Tool } from "../../tools/types";
import { markdownValue } from "../../util/markdown";
import { redact } from "../../util/redact";
import type { AgentHost } from "./host";

const both = ["talker", "worker"] as const;
const RESOURCE_LIMIT = 100;
const Id = z.string().min(1).max(256).describe("Server id from connector_status.");

interface View {
  servers: McpServerStatus[];
  authorizations: McpAuthorization[];
  catalogs: { server: string; resources: readonly McpResource[] }[];
}

const view = async (host: AgentHost, command: "mcp.status" | "mcp.reconnect", id?: string) =>
  ((await host.command(command, id ? { id } : {})) as { mcp: View }).mcp;

/** Errors and names come from the server: one line, secrets masked, never the address or headers. */
const clean = (text: string) => redact(text).replaceAll("\n", " ").slice(0, 400);

const NONE =
  "No MCP servers are active. The user adds them in Settings > MCP; in a folder that is not trusted yet they stay off.";

function describe(server: McpServerStatus, all: View): string {
  const signIn = all.authorizations.find((entry) => entry.server === server.id);
  const offered = server.available === undefined ? "" : ` of ${server.available} offered`;
  return [
    `## ${markdownValue(server.id)}`,
    `- state: ${server.state === "ready" ? "connected" : server.state}`,
    `- tools: ${server.tools}${offered}`,
    server.resources ? `- resources: ${server.resources}` : "",
    server.prompts ? `- prompts: ${server.prompts}` : "",
    server.state !== "ready" && (server.error ?? server.lastError)
      ? `- reason: ${clean(server.error ?? server.lastError ?? "")}`
      : "",
    server.nextRetryAt ? `- next retry: ${new Date(server.nextRetryAt).toISOString()}` : "",
    signIn?.state === "pending"
      ? "- to do: the sign-in is open; the user finishes it in their browser"
      : signIn?.state === "error"
        ? `- sign-in failed: ${clean(signIn.error ?? "unknown reason")}`
        : "",
    server.oauth && server.state !== "ready" && signIn?.state !== "pending"
      ? "- to do: the user signs in; start it with connector_sign_in, or they use Settings > MCP"
      : "",
  ]
    .filter(Boolean)
    .join("\n");
}

function report(all: View, servers = all.servers): ToolResult {
  return {
    ok: true,
    output: servers.length ? servers.map((server) => describe(server, all)).join("\n\n") : NONE,
    provenance: { source: "mcp", ref: "connector status" },
  };
}

/** The server with this id, or an error naming the ones that exist. */
function one(all: View, id: string): McpServerStatus {
  const found = all.servers.find((server) => server.id === id);
  if (found) return found;
  const known = all.servers.map((server) => server.id).join(", ");
  throw new Error(known ? `There is no server ${id}. Servers: ${known}.` : NONE);
}

export function connectorTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      name: "connector_status",
      description: connectorStatus,
      group: "connector",
      loading: "rare",
      roles: both,
      permission: () => "read",
      schema: z.object({}).strict(),
      async execute() {
        return report(await view(host, "mcp.status"));
      },
    }),
    defineTool({
      name: "connector_reconnect",
      description: connectorReconnect,
      group: "connector",
      loading: "rare",
      roles: both,
      permission: () => "network",
      timeoutMs: () => 180_000,
      schema: z.object({ id: Id }).strict(),
      async execute({ id }) {
        one(await view(host, "mcp.status"), id);
        const after = await view(host, "mcp.reconnect", id);
        return report(after, [one(after, id)]);
      },
    }),
    defineTool({
      name: "connector_sign_in",
      description: connectorSignIn,
      group: "connector",
      loading: "rare",
      roles: both,
      permission: () => "network",
      risk: ({ id }) => ({
        label: "Sign in to a connector",
        detail: `Starts the sign-in of MCP server ${id}.`,
      }),
      schema: z.object({ id: Id }).strict(),
      async execute({ id }) {
        one(await view(host, "mcp.status"), id);
        const { authorization } = (await host.command("mcp.oauth.start", { id })) as {
          authorization: McpAuthorization;
        };
        if (authorization.state === "authorized")
          return { ok: true, output: `Server ${id} is already signed in.` };
        if (authorization.state === "error" || !authorization.url)
          return {
            ok: false,
            output: "",
            error: `Sign-in of ${id} could not start: ${clean(authorization.error ?? "no sign-in page was offered")}. The user can check the server in Settings > MCP.`,
          };
        return {
          ok: true,
          // Not redacted: the link must arrive whole, and it carries no token.
          output: `Give the user this link to sign in themselves. The server connects on its own afterwards.\n\n[Sign in to ${id}](<${authorization.url}>)`,
        };
      },
    }),
    defineTool({
      name: "connector_list_resources",
      description: resourceList,
      group: "connector",
      loading: "rare",
      roles: both,
      permission: () => "read",
      schema: z.object({ server: Id.optional() }).strict(),
      async execute({ server }) {
        const all = await view(host, "mcp.status");
        if (server) one(all, server);
        const catalogs = all.catalogs.filter(
          (catalog) => catalog.resources.length && (!server || catalog.server === server),
        );
        let left = RESOURCE_LIMIT;
        const sections = catalogs.map((catalog) => {
          const listed = catalog.resources.slice(0, left);
          left -= listed.length;
          const more = catalog.resources.length - listed.length;
          return [
            `## ${markdownValue(catalog.server)}`,
            `Read one with the tool ${mcpToolName(catalog.server, "read_resource")}.`,
            ...listed.map(
              (resource) =>
                `- ${markdownValue(redact(resource.uri))}: ${clean(resource.name)}${resource.mimeType ? ` (${clean(resource.mimeType)})` : ""}${resource.description ? `. ${clean(resource.description)}` : ""}`,
            ),
            ...(more ? [`- ${more} more not shown`] : []),
          ].join("\n");
        });
        return {
          ok: true,
          output: sections.length ? sections.join("\n\n") : "No connected server offers resources.",
          provenance: { source: "mcp", ref: "resource list" },
        };
      },
    }),
  ];
}
