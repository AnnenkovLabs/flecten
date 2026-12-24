import type { McpProblem, McpServerView, McpToolView } from "../../shared/mcp";
import type { PermissionsConfig } from "../config/schema";
import { redact, redactKnown } from "../util/redact";
import { mcpAppMeta } from "./app-meta";
import { isHttpServerConfig, type McpServerConfig } from "./config";
import { type McpConnection, type McpServerStatus, parseSessionConfig } from "./connection";
import { serverName, toolExcluded } from "./exposure";
import { mcpToolIcon } from "./icon";
import { invalidConfigProblem } from "./problem";
import { mcpToolName, mcpToolTitle } from "./tools";

type Rules = PermissionsConfig["rules"];

/** What a running MCP session tells the view. */
export interface McpViewRuntime {
  statuses: McpServerStatus[];
  connections(): readonly McpConnection[];
}

export interface McpViewInput {
  /** `config.mcp.servers`, disabled ones included. */
  servers: Record<string, unknown>;
  runtime?: McpViewRuntime | undefined;
  modules?: Iterable<readonly [McpViewRuntime, string]> | undefined;
  rules?: Rules | undefined;
  /** Whether a call of this tool runs without a question in the current access mode. */
  free?: ((tool: string) => boolean) | undefined;
  /** What the sign-in of a remote server knows. */
  authorization?: (
    id: string,
  ) => { signedIn: boolean; problem?: McpProblem | undefined } | undefined;
}

/** A rule that says nothing but what to do with one tool. */
export function isToolRule(rule: Rules[number], tool: string): boolean {
  return (
    rule.action === "mcp" &&
    rule.tool === tool &&
    rule.pathPrefix === undefined &&
    rule.risk === undefined &&
    rule.requestKey === undefined &&
    rule.target === undefined &&
    rule.cwd === undefined
  );
}

/** The person's saved choice for one tool: the strictest rule that names exactly this tool. */
export function ruleAccess(rules: Rules, tool: string): McpToolView["access"] {
  const policies = new Set(
    rules.filter((rule) => isToolRule(rule, tool)).map((rule) => rule.policy),
  );
  if (policies.has("deny")) return "off";
  if (policies.has("ask")) return "ask";
  return policies.has("allow") ? "allow" : "default";
}

function toolViews(
  connection: McpConnection,
  { rules = [], free }: Pick<McpViewInput, "rules" | "free">,
): McpToolView[] {
  return connection.tools
    .map(({ definition, name }): McpToolView => {
      const id = name ?? mcpToolName(connection.id, definition.name);
      const app = mcpAppMeta(definition._meta);
      const icon = mcpToolIcon(definition.icons);
      const { readOnlyHint, destructiveHint } = definition.annotations ?? {};
      return {
        id,
        name: definition.name,
        title: mcpToolTitle(definition),
        description: definition.description ?? "",
        ...(readOnlyHint === undefined ? {} : { readOnly: readOnlyHint }),
        ...(destructiveHint === undefined ? {} : { destructive: destructiveHint }),
        ...(icon ? { icon } : {}),
        ...(app.uri ? { app: app.uri } : {}),
        ...(app.model ? {} : { appOnly: true }),
        ...(free?.(id) ? { free: true } : {}),
        access: toolExcluded(connection.config, definition.name) ? "off" : ruleAccess(rules, id),
      };
    })
    .sort((left, right) => left.title.localeCompare(right.title));
}

type Addressed =
  | { url: string; headers: Record<string, string> }
  | { command: string; args: string[]; env: Record<string, string> };

/** The address or command line, without query values or saved secrets. */
export function mcpTarget(config: Addressed): string {
  if (!("url" in config))
    return redactKnown(
      redact([config.command, ...config.args].join(" ")),
      Object.values(config.env),
    );
  const url = new URL(config.url);
  const names = [...url.searchParams.keys()];
  url.username = "";
  url.password = "";
  url.search = "";
  url.hash = "";
  const query = names.map((name) => `${encodeURIComponent(name)}=…`).join("&");
  return `${redactKnown(redact(url.href), Object.values(config.headers))}${query ? `?${query}` : ""}`;
}

function serverView(
  id: string,
  config: McpServerConfig,
  status: McpServerStatus | undefined,
  connection: McpConnection | undefined,
  input: McpViewInput,
): McpServerView {
  const about = connection?.server;
  const website = config.website ?? about?.websiteUrl;
  const description = config.description ?? about?.description;
  const authorization = isHttpServerConfig(config) ? input.authorization?.(id) : undefined;
  const state = config.enabled ? (status?.state ?? "closed") : "closed";
  const problem = state === "ready" ? undefined : (authorization?.problem ?? status?.problem);
  return {
    id,
    name: (connection && serverName(connection)) ?? config.name ?? id,
    ...(connection?.icon ? { icon: connection.icon } : {}),
    ...(website ? { website } : {}),
    ...(description ? { description } : {}),
    kind: isHttpServerConfig(config) ? "remote" : "local",
    target: mcpTarget(config),
    enabled: config.enabled,
    state,
    ...(problem ? { problem } : {}),
    ...(authorization?.signedIn ? { signedIn: true } : {}),
    ...(config.readOnly ? { readOnly: true } : {}),
    ...(connection?.protocol ? { protocol: connection.protocol } : {}),
    tools: connection && config.enabled ? toolViews(connection, input) : [],
  };
}

function unreadable(id: string, input: unknown, error: unknown): McpServerView {
  return {
    id,
    name: id,
    kind: typeof input === "object" && input !== null && "url" in input ? "remote" : "local",
    target: "",
    enabled: true,
    state: "failed",
    problem: invalidConfigProblem(error),
    tools: [],
  };
}

function views(runtime: McpViewRuntime | undefined) {
  const statuses = new Map(runtime?.statuses.map((status) => [status.id, status]));
  const connections = new Map(runtime?.connections().map((entry) => [entry.id, entry]));
  return { statuses, connections };
}

/** Every saved server, disabled ones too, followed by the servers that modules bring. */
export function mcpServerViews(input: McpViewInput): McpServerView[] {
  const saved = views(input.runtime);
  const result = Object.entries(input.servers).map(([id, raw]) => {
    let config: McpServerConfig;
    try {
      config = parseSessionConfig(raw);
    } catch (error) {
      return unreadable(id, raw, error);
    }
    return serverView(id, config, saved.statuses.get(id), saved.connections.get(id), input);
  });
  for (const [runtime, module] of input.modules ?? []) {
    for (const connection of runtime.connections()) {
      const { id, config, status } = connection;
      result.push({ ...serverView(id, config, status, connection, input), module });
    }
  }
  return result;
}
