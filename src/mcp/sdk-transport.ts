import { basename, resolve } from "node:path";
import {
  type AuthProvider,
  Client,
  type ClientOptions,
  extractWWWAuthenticateParams,
  OAuthError,
  OAuthErrorCode,
  SdkHttpError,
  SSEClientTransport,
  StreamableHTTPClientTransport,
  type Transport,
  UnauthorizedError,
} from "@modelcontextprotocol/client";
import { getDefaultEnvironment, StdioClientTransport } from "@modelcontextprotocol/client/stdio";
import { MCP_APP_MIME } from "../../shared/mcp";
import type { McpHttpServerConfig, McpServerConfig, McpStdioServerConfig } from "./config";
import { isHttpServerConfig } from "./config";
import { McpOAuthError, type TokenProvider } from "./oauth";
import { originFetch } from "./origin-fetch";

export const CLIENT_INFO = { name: "flecten", version: "0.1.0" };
/** First protocol revision that can be pinned; older ones are asked for in `initialize`. */
const FIRST_PINNABLE_VERSION = "2026-07-28";
const SSE_FALLBACK_STATUS = new Set([400, 404, 405]);
const MAX_STDERR = 8000;

export interface McpClientSetup {
  elicitation: boolean;
  listChanged: NonNullable<ClientOptions["listChanged"]>;
  maxPages: number;
  signal?: AbortSignal | undefined;
}

function negotiation(config: McpServerConfig): Partial<ClientOptions> {
  const wanted = isHttpServerConfig(config) ? (config.protocolVersion ?? "auto") : config.protocol;
  const probeTimeout = isHttpServerConfig(config)
    ? config.timeoutMs
    : Math.min(config.timeoutMs, 10_000);
  const probe = { timeoutMs: probeTimeout, maxRetries: 0 };
  if (wanted === "auto" || wanted === "legacy")
    return { versionNegotiation: { mode: wanted, probe } };
  if (wanted >= FIRST_PINNABLE_VERSION)
    return { versionNegotiation: { mode: { pin: wanted }, probe } };
  return { versionNegotiation: { mode: "legacy" }, supportedProtocolVersions: [wanted] };
}

function createClient(options: ClientOptions, setup: McpClientSetup): Client {
  return new Client(CLIENT_INFO, {
    ...options,
    listMaxPages: setup.maxPages,
    listChanged: setup.listChanged,
    capabilities: {
      ...(setup.elicitation ? { elicitation: { form: {}, url: {} } } : {}),
      extensions: { "io.modelcontextprotocol/ui": { mimeTypes: [MCP_APP_MIME] } },
    },
  });
}

function rejectedRefresh(error: unknown): boolean {
  return (
    (error instanceof OAuthError && error.code === OAuthErrorCode.InvalidGrant) ||
    (error instanceof McpOAuthError && error.code === "refresh_unavailable")
  );
}

/** Background requests only use and refresh a saved token: they never start a sign-in. */
function authProvider(provider: TokenProvider): AuthProvider {
  const unlessRejected = async (load: () => unknown): Promise<string | undefined> => {
    try {
      return (await load()) as string | undefined;
    } catch (error) {
      if (rejectedRefresh(error)) return undefined;
      throw error;
    }
  };
  return {
    token: () => unlessRejected(() => provider.getToken()),
    async onUnauthorized({ response }) {
      provider.challenge?.(extractWWWAuthenticateParams(response).scope);
      if ((await unlessRejected(() => provider.refresh?.())) === undefined)
        throw new UnauthorizedError();
    },
  };
}

async function connectHttp(
  config: McpHttpServerConfig,
  provider: TokenProvider | undefined,
  setup: McpClientSetup,
): Promise<{ client: Client; transport: Transport }> {
  const url = new URL(config.url);
  const options = {
    requestInit: { headers: config.headers },
    fetch: originFetch(config.url),
    ...(provider ? { authProvider: authProvider(provider) } : {}),
  };
  const open = async (client: Client, transport: Transport) => {
    try {
      await client.connect(transport, {
        timeout: config.timeoutMs,
        ...(setup.signal ? { signal: setup.signal } : {}),
      });
      return { client, transport };
    } catch (error) {
      await client.close().catch(() => undefined);
      throw error;
    }
  };
  try {
    return await open(
      createClient(negotiation(config), setup),
      new StreamableHTTPClientTransport(url, { ...options, onInsufficientScope: "throw" }),
    );
  } catch (error) {
    if (!(error instanceof SdkHttpError) || !SSE_FALLBACK_STATUS.has(error.status)) throw error;
    // Servers from before Streamable HTTP speak only SSE.
    try {
      return await open(
        createClient({ versionNegotiation: { mode: "legacy" } }, setup),
        new SSEClientTransport(url, options),
      );
    } catch {
      throw error;
    }
  }
}

async function connectStdio(
  config: McpStdioServerConfig,
  cwd: string,
  setup: McpClientSetup,
  onStderr: (text: string) => void,
): Promise<{ client: Client; transport: Transport }> {
  const env: Record<string, string> = { ...getDefaultEnvironment(), ...config.env };
  if (
    basename(config.command) === config.command &&
    !Bun.which(config.command, { PATH: env.PATH ?? env.Path ?? "" })
  )
    throw Object.assign(new Error(`${config.command} is not installed`), { code: "ENOENT" });
  const transport = new StdioClientTransport({
    command: config.command,
    args: config.args,
    env,
    cwd: resolve(cwd, config.cwd ?? "."),
    stderr: "pipe",
    maxBufferSize: 10 * 1024 * 1024,
  });
  let stderr = "";
  transport.stderr?.on("data", (chunk: Uint8Array | string) => {
    stderr = `${stderr}${String(chunk)}`.slice(-MAX_STDERR);
    onStderr(stderr);
  });
  const client = createClient(negotiation(config), setup);
  try {
    await client.connect(transport, {
      timeout: Math.min(config.timeoutMs, 15_000),
      ...(setup.signal ? { signal: setup.signal } : {}),
    });
    return { client, transport };
  } catch (error) {
    await client.close().catch(() => undefined);
    throw error;
  }
}

/** A connected SDK client for a local process or a remote address. */
export function openClient(
  config: McpServerConfig,
  cwd: string,
  provider: TokenProvider | undefined,
  setup: McpClientSetup,
  onStderr: (text: string) => void,
): Promise<{ client: Client; transport: Transport }> {
  return isHttpServerConfig(config)
    ? connectHttp(config, provider, setup)
    : connectStdio(config, cwd, setup, onStderr);
}
