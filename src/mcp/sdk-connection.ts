import {
  type Client,
  InsufficientScopeError,
  SdkError,
  SdkErrorCode,
  SdkHttpError,
} from "@modelcontextprotocol/client";
import { isHttpServerConfig, type McpServerConfig } from "./config";
import {
  applyHealth,
  loadCatalogs,
  loadConnectionTools,
  type McpConnection,
  type McpSessionOptions,
  pushMcpLog,
  refreshInstructions,
  scheduleCatalogRefresh,
  scheduleToolsRefresh,
} from "./connection";
import { ELICITATION_WAIT_MS } from "./elicitation";
import { McpHealth } from "./health";
import { mcpIcon, mcpSavedIcon, siteIcon } from "./icon";
import { mcpOAuthConsent, StoreTokenProvider, type TokenProvider } from "./oauth";
import { mcpProblem, mcpRetries } from "./problem";
import { McpPromptCatalog } from "./prompts";
import { McpResourceCatalog } from "./resources";
import { openClient } from "./sdk-transport";
import { MAX_TOOL_PAGES } from "./tools";

const MAX_LISTEN_DELAY_MS = 60_000;

/** Forget a client that no longer works, so the next call or retry opens a new one. */
function release(connection: McpConnection): Client | undefined {
  const client = connection.sdk;
  connection.sdk = undefined;
  connection.catalogs = undefined;
  connection.apps = undefined;
  return client;
}

export async function closeConnection(connection: McpConnection): Promise<void> {
  connection.health?.close();
  await release(connection)
    ?.close()
    .catch(() => undefined);
  connection.status.state = "closed";
}

function drop(connection: McpConnection, client: Client, reason: unknown): void {
  if (connection.sdk !== client || connection.health?.state === "closed") return;
  release(connection);
  void client.close().catch(() => undefined);
  connection.health?.markDegraded(reason);
}

/** A tool call that shows the connection or the sign-in is gone updates the server state at once. */
export function callFailed(connection: McpConnection, client: Client, error: unknown): void {
  const { kind } = mcpProblem(error, { config: connection.config });
  // The next sign-in has to ask for what was missing.
  if (error instanceof InsufficientScopeError)
    connection.provider?.challenge?.(error.requiredScope);
  if (kind === "sign_in" || kind === "key_rejected") {
    // A plain 403 can be about one tool only.
    if (!(error instanceof SdkHttpError && error.status === 403)) drop(connection, client, error);
    return;
  }
  // 404 on an open connection means the server forgot the session.
  const expired = error instanceof SdkHttpError && error.status === 404;
  if (isHttpServerConfig(connection.config) && (expired || kind === "unreachable"))
    drop(connection, client, new SdkError(SdkErrorCode.ConnectionClosed, (error as Error).message));
}

/** The SDK opens the change subscription once; a dropped one is opened again here. */
async function keepListening(
  connection: McpConnection,
  client: Client,
  onReopen: () => void,
): Promise<void> {
  let subscription = client.autoOpenedSubscription;
  let delay = 1000;
  while (subscription) {
    const filter = subscription.honoredFilter;
    if ((await subscription.closed) === "local") return;
    subscription = undefined;
    while (!subscription) {
      await new Promise((done) => setTimeout(done, delay).unref());
      if (connection.sdk !== client) return;
      delay = Math.min(delay * 2, MAX_LISTEN_DELAY_MS);
      subscription = await client.listen(filter).catch(() => undefined);
    }
    onReopen();
  }
}

function answerElicitation(
  connection: McpConnection,
  client: Client,
  options: McpSessionOptions,
): void {
  const broker = options.elicitation;
  if (!broker) return;
  client.setRequestHandler("elicitation/create", async (request, context) => {
    try {
      return await broker.request(
        connection.id,
        request.params,
        AbortSignal.any([context.mcpReq.signal, AbortSignal.timeout(ELICITATION_WAIT_MS)]),
      );
    } catch {
      return { action: "decline" as const };
    }
  });
}

async function openConnection(
  connection: McpConnection,
  cwd: string,
  provider: TokenProvider | undefined,
  options: McpSessionOptions,
  onChange: () => void,
  signal: AbortSignal,
): Promise<void> {
  const config = connection.config;
  await release(connection)
    ?.close()
    .catch(() => undefined);
  connection.stderr = undefined;
  const showIcon = (icon: string | undefined) => {
    if (!icon || icon === connection.icon) return;
    connection.icon = icon;
    onChange();
  };
  // Loaded before connecting, so a server that waits for a sign-in has its picture too.
  const picture = config.icon ?? (isHttpServerConfig(config) ? siteIcon(config.url) : undefined);
  if (picture && !connection.icon)
    void mcpSavedIcon(picture).then((icon) => {
      if (!connection.icon) showIcon(icon);
    });
  const toolsChanged = () => scheduleToolsRefresh(connection, onChange);
  const resourcesChanged = () => {
    connection.apps = undefined;
    connection.catalogs?.resources.invalidate();
    scheduleCatalogRefresh(connection, options, onChange);
  };
  const promptsChanged = () => {
    connection.catalogs?.prompts.invalidate();
    scheduleCatalogRefresh(connection, options, onChange);
  };
  const watch = (onChanged: () => void) => ({ autoRefresh: false, debounceMs: 0, onChanged });
  const { client, transport } = await openClient(
    config,
    cwd,
    provider,
    {
      elicitation: options.elicitation !== undefined && options.interactive !== false,
      listChanged: {
        tools: watch(toolsChanged),
        resources: watch(resourcesChanged),
        prompts: watch(promptsChanged),
      },
      maxPages: MAX_TOOL_PAGES,
      signal,
    },
    (stderr) => {
      connection.stderr = stderr;
    },
  );
  try {
    signal.throwIfAborted();
    connection.sdk = client;
    if (options.interactive !== false) answerElicitation(connection, client, options);
    connection.protocol = client.getNegotiatedProtocolVersion();
    connection.server = client.getServerVersion();
    // Written by the process while connecting, after the reset above.
    const { stderr } = connection as McpConnection;
    if (stderr?.trim()) pushMcpLog(connection, stderr.trim());

    if (isHttpServerConfig(config)) {
      // A remote transport reports stream hiccups as errors; a failing call decides.
      client.onerror = (error: Error) => pushMcpLog(connection, error.message);
    } else {
      const closed = () =>
        drop(
          connection,
          client,
          new SdkError(SdkErrorCode.ConnectionClosed, "MCP stdio server process closed"),
        );
      transport.onclose = closed;
      transport.onerror = (error: Error) => drop(connection, client, error);
      client.onclose = closed;
      client.onerror = (error: Error) => drop(connection, client, error);
    }

    await loadConnectionTools(connection, signal);

    const capabilities = client.getServerCapabilities();
    if (capabilities?.resources !== undefined || capabilities?.prompts !== undefined) {
      const current = () => connection.sdk;
      connection.catalogs = {
        resources: new McpResourceCatalog(current, config.timeoutMs),
        prompts: new McpPromptCatalog(current, config.timeoutMs),
        resourceItems: [],
        resourceTemplates: [],
        promptItems: [],
      };
      await loadCatalogs(connection, signal);
    }
    refreshInstructions(connection, options);
    void keepListening(connection, client, () => {
      toolsChanged();
      resourcesChanged();
      promptsChanged();
    });
    void mcpIcon(connection.server?.icons).then(showIcon);
  } catch (error) {
    release(connection);
    await client.close().catch(() => undefined);
    throw error;
  }
}

function tokenProvider(
  id: string,
  config: McpServerConfig,
  options: McpSessionOptions,
): TokenProvider | undefined {
  if (!isHttpServerConfig(config)) return undefined;
  if (options.oauth !== undefined && config.oauth !== undefined)
    return new StoreTokenProvider({ ...options.oauth, server: id, config });
  return options.tokenProviderFor?.(id, config) ?? options.tokenProvider;
}

/** Registers one server and starts connecting it; `ready` settles when the first attempt ends. */
export function connectServer(
  id: string,
  config: McpServerConfig,
  cwd: string,
  options: McpSessionOptions,
  onChange: () => void,
): { connection: McpConnection; ready: Promise<void> } {
  const consent = isHttpServerConfig(config) ? mcpOAuthConsent(id, config) : undefined;
  const connection: McpConnection = {
    id,
    config,
    status: {
      id,
      state: "connecting",
      tools: 0,
      ...(config.readOnly === true ? { readOnly: true } : {}),
      ...(consent ? { oauth: consent } : {}),
    },
    tools: [],
    logs: [],
  };
  const provider = tokenProvider(id, config, options);
  connection.provider = provider;
  const remote = isHttpServerConfig(config);
  const health = new McpHealth({
    ...(options.health ?? {}),
    connect: (signal) => openConnection(connection, cwd, provider, options, onChange, signal),
    // A local server that never started is not restarted on a timer.
    shouldRetry: (error, connectedBefore) =>
      (remote || connectedBefore) &&
      mcpRetries(mcpProblem(error, { config: connection.config }).kind),
    onChange: (snapshot) => {
      applyHealth(connection, snapshot);
      if (snapshot.state !== "connecting" && snapshot.state !== "closed") onChange();
    },
  });
  connection.health = health;
  return { connection, ready: health.reconnect() };
}
