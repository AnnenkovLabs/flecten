import { resolve } from "node:path";
import { Client } from "@modelcontextprotocol/client";
import { getDefaultEnvironment, StdioClientTransport } from "@modelcontextprotocol/client/stdio";
import { redact } from "../util/redact";
import type { McpStdioServerConfig } from "./config";
import {
  applyHealth,
  CLIENT_INFO,
  loadCatalogs,
  loadConnectionTools,
  type McpConnection,
  type McpServerStatus,
  type McpSessionOptions,
  pushMcpLog,
  refreshInstructions,
  scheduleCatalogRefresh,
  scheduleToolsRefresh,
} from "./connection";
import { McpHealth } from "./health";
import { McpPromptCatalog } from "./prompts";
import { McpResourceCatalog } from "./resources";
import { sdkRequestClient } from "./sdk-catalogs";
import { MAX_TOOL_PAGES } from "./tools";

const MAX_STDERR = 8000;

function connectionOptions(
  config: McpStdioServerConfig,
  elicitation: boolean,
): ConstructorParameters<typeof Client>[1] {
  const mode =
    config.protocol === "auto"
      ? "auto"
      : config.protocol === "legacy"
        ? "legacy"
        : { pin: config.protocol };
  return {
    listMaxPages: MAX_TOOL_PAGES,
    versionNegotiation: {
      mode,
      probe: { timeoutMs: Math.min(config.timeoutMs, 10_000), maxRetries: 0 },
    },
    ...(elicitation ? { capabilities: { elicitation: {} } } : {}),
  };
}

function connectError(error: unknown, stderr: string): string {
  const message = error instanceof Error ? error.message : String(error);
  const detail = stderr.trim();
  return redact(detail ? `${message}\n${detail.slice(-2000)}` : message);
}

async function openStdioClient(
  connection: McpConnection,
  config: McpStdioServerConfig,
  cwd: string,
  options: McpSessionOptions,
  onChange: () => void,
  onDrop: (client: Client, reason: unknown) => void,
  signal?: AbortSignal,
): Promise<void> {
  let client: Client | undefined;
  let stderr = "";
  try {
    client = new Client(CLIENT_INFO, connectionOptions(config, options.elicitation !== undefined));
    const transport = new StdioClientTransport({
      command: config.command,
      args: config.args,
      env: { ...getDefaultEnvironment(), ...config.env },
      cwd: resolve(cwd, config.cwd ?? "."),
      stderr: "pipe",
      maxBufferSize: 10 * 1024 * 1024,
    });
    transport.stderr?.on("data", (chunk: Uint8Array | string) => {
      stderr = `${stderr}${String(chunk)}`.slice(-MAX_STDERR);
    });
    const connectTimeout = Math.min(config.timeoutMs, 15_000);
    await client.connect(transport, {
      timeout: connectTimeout,
      ...(signal === undefined ? {} : { signal }),
    });

    const activeClient = client;
    connection.catalogs?.resources.close();
    connection.catalogs?.prompts.close();
    connection.catalogs = undefined;
    connection.sdk = activeClient;
    const protocol = activeClient.getNegotiatedProtocolVersion();
    if (protocol) {
      connection.protocol = protocol;
      connection.status.protocol = protocol;
    }
    if (stderr.trim().length > 0) pushMcpLog(connection, stderr.trim());

    const drop = (reason: unknown): void => onDrop(activeClient, reason);
    transport.onclose = () => drop(new Error("MCP stdio server process closed unexpectedly"));
    transport.onerror = (error: Error) => drop(error);
    activeClient.onclose = () => drop(new Error("MCP stdio client closed unexpectedly"));
    activeClient.onerror = (error: Error) => drop(error);

    await loadConnectionTools(connection, signal);

    const capabilities = activeClient.getServerCapabilities();
    if (capabilities?.resources !== undefined || capabilities?.prompts !== undefined) {
      const adapter = sdkRequestClient(activeClient, config.timeoutMs);
      connection.catalogs = {
        resources: new McpResourceCatalog(adapter),
        prompts: new McpPromptCatalog(adapter),
        resourceItems: [],
        resourceTemplates: [],
        promptItems: [],
      };
      await loadCatalogs(connection, signal ?? AbortSignal.timeout(config.timeoutMs));
      refreshInstructions(connection, options);
      connection.catalogs.resources.onChange(() =>
        scheduleCatalogRefresh(connection, options, onChange),
      );
      connection.catalogs.prompts.onChange(() =>
        scheduleCatalogRefresh(connection, options, onChange),
      );
    } else {
      refreshInstructions(connection, options);
    }

    activeClient.setNotificationHandler("notifications/tools/list_changed", () => {
      scheduleToolsRefresh(connection, onChange);
    });
    if (options.elicitation !== undefined) {
      const broker = options.elicitation;
      activeClient.setRequestHandler("elicitation/create", async (request, context) => {
        try {
          return await broker.request(
            connection.id,
            request.params,
            AbortSignal.any([context.mcpReq.signal, AbortSignal.timeout(config.timeoutMs)]),
          );
        } catch {
          return { action: "decline" as const };
        }
      });
    }
  } catch (error) {
    if (connection.sdk === client) connection.sdk = undefined;
    await client?.close().catch(() => undefined);
    throw new Error(connectError(error, stderr), { cause: error });
  }
}

export async function connectStdio(
  id: string,
  config: McpStdioServerConfig,
  cwd: string,
  options: McpSessionOptions,
  onChange: () => void,
): Promise<{ connection?: McpConnection; status: McpServerStatus }> {
  const status: McpServerStatus = {
    id,
    state: "ready",
    tools: 0,
    ...(config.readOnly === true ? { readOnly: true } : {}),
  };
  const connection: McpConnection = {
    id,
    config,
    status,
    tools: [],
    diagnostics: [],
    logs: [],
  };

  let health: McpHealth | undefined;
  const handleDrop = (deadClient: Client, reason: unknown): void => {
    if (connection.sdk !== deadClient) return;
    if (connection.status.state === "closed" || health?.state === "closed") return;
    connection.sdk = undefined;
    connection.catalogs?.resources.close();
    connection.catalogs?.prompts.close();
    connection.catalogs = undefined;
    void deadClient.close().catch(() => undefined);
    health?.markDegraded(reason);
  };

  try {
    await openStdioClient(connection, config, cwd, options, onChange, handleDrop);
  } catch (error) {
    return {
      status: {
        id,
        state: "failed",
        tools: 0,
        error: redact(error instanceof Error ? error.message : String(error)),
      },
    };
  }

  health = new McpHealth({
    ...(options.health ?? {}),
    connect: async (signal) => {
      await openStdioClient(connection, config, cwd, options, onChange, handleDrop, signal);
    },
    onChange: (snapshot) => {
      applyHealth(connection, snapshot);
      if (snapshot.state === "ready" || snapshot.state === "degraded") onChange();
    },
  });
  health.markReady();
  connection.health = health;
  return { connection, status };
}
