import type { Client, Implementation, Tool as McpTool } from "@modelcontextprotocol/client";
import type { McpApp, McpProblem } from "../../shared/mcp";
import { redact } from "../util/redact";
import { type McpHttpServerConfig, type McpServerConfig, parseMcpServerConfig } from "./config";
import type { McpElicitationBroker } from "./elicitation";
import type { McpHealth, McpHealthSnapshot } from "./health";
import type { McpOAuthConsent, McpOAuthOptions, TokenProvider } from "./oauth";
import { mcpProblem } from "./problem";
import { DEFAULT_MCP_CATALOG_BUDGET, renderMcpCatalogs } from "./prompt";
import type { McpPrompt, McpPromptCatalog } from "./prompts";
import type { McpResource, McpResourceCatalog, McpResourceTemplate } from "./resources";

const MAX_LOG_LINES = 50;
const MAX_LOG_LINE = 1000;

export type McpServerState = "connecting" | "ready" | "degraded" | "closed" | "failed";

export interface McpServerStatus {
  id: string;
  state: McpServerState;
  tools: number;
  available?: number;
  protocol?: string;
  error?: string;
  lastError?: string;
  problem?: McpProblem;
  nextRetryAt?: number;
  resources?: number;
  resourceTemplates?: number;
  prompts?: number;
  diagnostics?: string[];
  readOnly?: boolean;
  oauth?: McpOAuthConsent;
  logs?: string[];
}

export interface McpServerCatalogs {
  server: string;
  resources: McpResourceCatalog;
  prompts: McpPromptCatalog;
  resourceItems: McpResource[];
  resourceTemplates: McpResourceTemplate[];
  promptItems: McpPrompt[];
}

export interface McpSessionOptions {
  tokenProvider?: TokenProvider;
  tokenProviderFor?: (server: string, config: McpHttpServerConfig) => TokenProvider | undefined;
  oauth?: McpOAuthOptions;
  catalogBudgetChars?: number;
  health?: {
    baseDelayMs?: number;
    maxDelayMs?: number;
    maxAttempts?: number;
    now?: () => number;
  };
  elicitation?: McpElicitationBroker;
  /** False returns while the servers are still connecting; each one appears when it is done. */
  wait?: boolean;
  /** Called when a server changes on its own: it connected, failed or changed its lists. */
  onChange?: () => void;
  /** False when nobody can answer a question or sign in during a run. */
  interactive?: boolean;
}

export interface LoadedTool {
  definition: McpTool;
  /** Name the model calls, set when the tools are exposed. */
  name?: string;
}

export interface CatalogSurface {
  resources: McpResourceCatalog;
  prompts: McpPromptCatalog;
  resourceItems: McpResource[];
  resourceTemplates: McpResourceTemplate[];
  promptItems: McpPrompt[];
  refresh?: Promise<void> | undefined;
}

export interface McpConnection {
  id: string;
  config: McpServerConfig;
  status: McpServerStatus;
  tools: LoadedTool[];
  available?: number | undefined;
  protocol?: string | undefined;
  instructions?: string | undefined;
  sdk?: Client | undefined;
  /** What the server says about itself. */
  server?: Implementation | undefined;
  icon?: string | undefined;
  stderr?: string | undefined;
  provider?: TokenProvider | undefined;
  /** Widget pages read through this connection, by address. */
  apps?: Map<string, Omit<McpApp, "saved">> | undefined;
  catalogs?: CatalogSurface | undefined;
  health?: McpHealth | undefined;
  logs: string[];
  toolsRefresh?: Promise<void> | undefined;
}

export function pushMcpLog(connection: McpConnection, message: string): void {
  const line = redact(message).trimEnd().slice(0, MAX_LOG_LINE);
  if (line.length === 0) return;
  connection.logs.push(line);
  if (connection.logs.length > MAX_LOG_LINES) {
    connection.logs.splice(0, connection.logs.length - MAX_LOG_LINES);
  }
  connection.status.logs = connection.logs.slice(-10);
}

function errorText(error: unknown): string {
  return redact(error instanceof Error ? error.message : String(error));
}

function replace<T>(target: T[], source: readonly T[]): void {
  target.length = 0;
  target.push(...source);
}

async function optional<T>(load: () => Promise<T>): Promise<T | undefined> {
  try {
    return await load();
  } catch {
    return undefined;
  }
}

export function applyHealth(connection: McpConnection, snapshot: McpHealthSnapshot): void {
  const status = connection.status;
  status.state = snapshot.state;
  if (snapshot.failure !== undefined) {
    const problem = mcpProblem(snapshot.failure, {
      config: connection.config,
      stderr: connection.stderr,
    });
    status.problem = problem;
    status.error = problem.detail;
    status.lastError = problem.detail;
    pushMcpLog(connection, problem.detail);
  } else if (snapshot.lastError === undefined) {
    delete status.error;
    delete status.lastError;
  }
  if (snapshot.state === "ready") delete status.problem;
  if (snapshot.nextRetryAt === undefined) delete status.nextRetryAt;
  else status.nextRetryAt = snapshot.nextRetryAt;
}

export function updateCatalogStatus(connection: McpConnection): void {
  const catalogs = connection.catalogs;
  if (catalogs === undefined) return;
  connection.status.resources = catalogs.resourceItems.length;
  connection.status.prompts = catalogs.promptItems.length;
  if (catalogs.resourceTemplates.length > 0) {
    connection.status.resourceTemplates = catalogs.resourceTemplates.length;
  } else {
    delete connection.status.resourceTemplates;
  }
}

export function refreshInstructions(connection: McpConnection, options: McpSessionOptions): void {
  const catalogs = connection.catalogs;
  const base = connection.sdk?.getInstructions() ?? "";
  if (catalogs === undefined) {
    if (base.length === 0) delete connection.instructions;
    else connection.instructions = base;
    return;
  }
  const catalog = renderMcpCatalogs(
    [
      {
        server: connection.id,
        resources: catalogs.resourceItems,
        resourceTemplates: catalogs.resourceTemplates,
        prompts: catalogs.promptItems,
      },
    ],
    options.catalogBudgetChars ?? DEFAULT_MCP_CATALOG_BUDGET,
  );
  const parts = [base, catalog ?? ""].filter((part) => part.length > 0);
  if (parts.length === 0) delete connection.instructions;
  else connection.instructions = parts.join("\n\n");
}

export async function loadCatalogs(connection: McpConnection, signal?: AbortSignal): Promise<void> {
  const catalogs = connection.catalogs;
  if (catalogs === undefined) return;
  const caps = connection.sdk?.getServerCapabilities();
  const hasResources = caps === undefined || caps.resources !== undefined;
  const hasPrompts = caps === undefined || caps.prompts !== undefined;
  const bounded = signal ?? AbortSignal.timeout(connection.config.timeoutMs);
  const [resources, templates, prompts] = await Promise.all([
    hasResources ? optional(() => catalogs.resources.listAllResources(bounded)) : undefined,
    hasResources ? optional(() => catalogs.resources.listAllResourceTemplates(bounded)) : undefined,
    hasPrompts ? optional(() => catalogs.prompts.listAllPrompts(bounded)) : undefined,
  ]);
  if (resources !== undefined) replace(catalogs.resourceItems, resources);
  if (templates !== undefined) replace(catalogs.resourceTemplates, templates);
  if (prompts !== undefined) replace(catalogs.promptItems, prompts);
  updateCatalogStatus(connection);
}

export async function loadConnectionTools(
  connection: McpConnection,
  signal?: AbortSignal,
): Promise<void> {
  if (connection.sdk === undefined) return;
  const listed = await connection.sdk.listTools(undefined, {
    timeout: connection.config.timeoutMs,
    cacheMode: "refresh",
    ...(signal === undefined ? {} : { signal }),
  });
  const sorted = listed.tools.slice().sort((left, right) => left.name.localeCompare(right.name));
  replace(
    connection.tools,
    sorted.map((definition) => ({ definition })),
  );
  connection.available = listed.tools.length;
}

export function scheduleCatalogRefresh(
  connection: McpConnection,
  options: McpSessionOptions,
  onChange: () => void,
): void {
  const catalogs = connection.catalogs;
  if (catalogs === undefined) return;
  const run = async (): Promise<void> => {
    try {
      await loadCatalogs(connection);
      refreshInstructions(connection, options);
      onChange();
    } catch (error) {
      pushMcpLog(connection, `MCP catalog refresh failed: ${errorText(error)}`);
    }
  };
  catalogs.refresh = (catalogs.refresh ?? Promise.resolve()).catch(() => undefined).then(run);
}

export function scheduleToolsRefresh(connection: McpConnection, onChange: () => void): void {
  const run = async (): Promise<void> => {
    try {
      await loadConnectionTools(connection);
      onChange();
    } catch (error) {
      pushMcpLog(connection, `MCP tools/list_changed refresh failed: ${errorText(error)}`);
    }
  };
  connection.toolsRefresh = (connection.toolsRefresh ?? Promise.resolve())
    .catch(() => undefined)
    .then(run);
}

export function parseSessionConfig(input: unknown): McpServerConfig {
  if (typeof input === "object" && input !== null && "url" in input) {
    const rest = { ...(input as Record<string, unknown>) };
    delete rest.env;
    return parseMcpServerConfig(rest);
  }
  return parseMcpServerConfig(input);
}
