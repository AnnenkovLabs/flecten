import type { Tool } from "../tools/types";
import type { McpServerConfig } from "./config";
import {
  type McpConnection,
  type McpServerCatalogs,
  type McpServerState,
  type McpServerStatus,
  type McpSessionOptions,
  parseSessionConfig,
} from "./connection";
import {
  DEFAULT_MCP_CONTEXT_TOKENS,
  type McpContextResult,
  renderPromptContext,
  renderResourceContext,
} from "./context";
import { McpElicitationBroker } from "./elicitation";
import { exposeConnections } from "./exposure";
import type { McpHealthCounters } from "./health";
import { invalidConfigProblem } from "./problem";
import { closeConnection, connectServer } from "./sdk-connection";

export type {
  McpServerCatalogs,
  McpServerState,
  McpServerStatus,
  McpSessionOptions,
} from "./connection";

export interface McpRuntime {
  tools: Tool[];
  statuses: McpServerStatus[];
  instructions: Array<{ server: string; text: string }>;
  catalogs?: McpServerCatalogs[];
  close(): Promise<void>;
}

export interface McpServerHealthView {
  server: string;
  state: McpServerState;
  lastError?: string;
  nextRetryAt?: number;
  counters?: McpHealthCounters;
}

export interface McpContextOptions {
  budgetTokens?: number;
  signal?: AbortSignal;
}

export interface McpRuntimeLog {
  server: string;
  message: string;
}

export interface McpSessionRuntime extends McpRuntime {
  elicitation: McpElicitationBroker;
  health(serverId?: string): McpServerHealthView[];
  reconnect(serverId?: string): Promise<McpServerStatus[]>;
  /** Takes a new server list; only the servers whose connection settings changed reconnect. */
  apply(servers: Record<string, unknown>, options?: { wait?: boolean }): Promise<void>;
  /** Resolves when every first connection attempt that is running now has ended. */
  settled(): Promise<void>;
  connections(): McpConnection[];
  attachResource(
    serverId: string,
    uri: string,
    options?: McpContextOptions,
  ): Promise<McpContextResult>;
  invokePrompt(
    serverId: string,
    name: string,
    args?: Record<string, string>,
    options?: McpContextOptions,
  ): Promise<McpContextResult>;
  logs(serverId?: string, limit?: number): McpRuntimeLog[];
}

interface ServerEntry {
  id: string;
  /** The settings the entry was made from, to see whether they changed. */
  key: string;
  config?: McpServerConfig | undefined;
  status: McpServerStatus;
  connection?: McpConnection | undefined;
}

/** These change what the model sees, not the connection. */
function connectionKey(config: McpServerConfig): string {
  const { allowTools, offTools, readOnly, contextTokens, name, ...connection } = config;
  return JSON.stringify(connection);
}

function boundedSignal(config: { timeoutMs: number }, signal?: AbortSignal): AbortSignal {
  const timeout = AbortSignal.timeout(config.timeoutMs);
  return signal === undefined ? timeout : AbortSignal.any([signal, timeout]);
}

function contextBudget(connection: McpConnection, requested?: number): number {
  return requested ?? connection.config.contextTokens ?? DEFAULT_MCP_CONTEXT_TOKENS;
}

export async function connectMcpServers(
  servers: Record<string, unknown>,
  cwd: string,
  options: McpSessionOptions = {},
): Promise<McpSessionRuntime> {
  const ownsBroker = options.elicitation === undefined;
  const broker = options.elicitation ?? new McpElicitationBroker();
  const connectOptions: McpSessionOptions = { ...options, elicitation: broker };
  let open = true;
  let entries: ServerEntry[] = [];
  const statuses: McpServerStatus[] = [];
  const tools: Tool[] = [];
  const instructions: Array<{ server: string; text: string }> = [];
  const catalogs: McpServerCatalogs[] = [];
  // `apply` and `reconnect` change the same entries, so they take turns.
  let queue: Promise<unknown> = Promise.resolve();
  const inTurn = <T>(task: () => Promise<T>): Promise<T> => {
    const run = queue.then(task);
    queue = run.catch(() => undefined);
    return run;
  };

  const starting = new Set<Promise<void>>();

  const connections = (): McpConnection[] =>
    entries.flatMap((entry) => (entry.connection ? [entry.connection] : []));

  const rebuild = (): void => {
    if (!open) return;
    statuses.splice(0, statuses.length, ...entries.map((entry) => entry.status));
    exposeConnections(connections(), broker, options.interactive !== false, {
      tools,
      instructions,
      catalogs,
    });
  };

  const remove = async (entry: ServerEntry): Promise<void> => {
    broker.cancelServer(entry.id);
    if (entry.connection) await closeConnection(entry.connection);
  };

  /** Brings the entries in line with `servers` and returns the first attempts it started. */
  const sync = async (next: Record<string, unknown>): Promise<Promise<void>[]> => {
    const previous = new Map(entries.map((entry) => [entry.id, entry]));
    const started: Promise<void>[] = [];
    const closing: Promise<void>[] = [];
    const list: ServerEntry[] = [];
    for (const [id, input] of Object.entries(next)) {
      const old = previous.get(id);
      let config: McpServerConfig | undefined;
      let failure: unknown;
      try {
        config = parseSessionConfig(input);
      } catch (error) {
        failure = error;
      }
      if (config?.enabled === false) continue;
      const key = config ? connectionKey(config) : JSON.stringify(input);
      if (old && old.key === key) {
        previous.delete(id);
        old.config = config;
        if (old.connection && config) old.connection.config = config;
        list.push(old);
        continue;
      }
      if (!config) {
        const problem = invalidConfigProblem(failure);
        const status = { id, state: "failed" as const, tools: 0, error: problem.detail, problem };
        list.push({ id, key, status });
        continue;
      }
      if (old) {
        previous.delete(id);
        closing.push(remove(old));
      }
      const { connection, ready } = connectServer(id, config, cwd, connectOptions, () => {
        rebuild();
        options.onChange?.();
      });
      list.push({ id, key, config, connection, status: connection.status });
      const first = ready.then(rebuild);
      starting.add(first);
      void first.finally(() => starting.delete(first));
      started.push(first);
    }
    closing.push(...[...previous.values()].map(remove));
    entries = list;
    rebuild();
    await Promise.all(closing);
    return started;
  };

  const findEntry = (serverId: string): ServerEntry | undefined =>
    entries.find((entry) => entry.id === serverId);

  const requireEntry = (serverId: string): ServerEntry => {
    const entry = findEntry(serverId);
    if (entry === undefined) throw new Error(`Unknown MCP server "${serverId}"`);
    return entry;
  };

  const runtime: McpSessionRuntime = {
    tools,
    statuses,
    instructions,
    catalogs,
    elicitation: broker,
    connections,
    health(serverId?: string): McpServerHealthView[] {
      return statuses
        .filter((status) => serverId === undefined || status.id === serverId)
        .map((status) => {
          const connection = findEntry(status.id)?.connection;
          const counters = connection?.health?.snapshot().counters;
          const lastError = status.lastError ?? status.error;
          return {
            server: status.id,
            state: status.state,
            ...(lastError === undefined ? {} : { lastError }),
            ...(status.nextRetryAt === undefined ? {} : { nextRetryAt: status.nextRetryAt }),
            ...(counters === undefined ? {} : { counters }),
          };
        });
    },
    async reconnect(serverId?: string): Promise<McpServerStatus[]> {
      // Only the choice takes its turn: a server that hangs must not hold up `apply`.
      const targets = await inTurn(async () =>
        serverId === undefined ? [...entries] : entries.filter((entry) => entry.id === serverId),
      );
      if (serverId !== undefined && targets.length === 0) {
        throw new Error(`Unknown MCP server "${serverId}"`);
      }
      const results: McpServerStatus[] = [];
      for (const entry of targets) {
        await entry.connection?.health?.reconnect();
        results.push(entry.status);
        rebuild();
      }
      return results;
    },
    async apply(next, applying = {}) {
      const started = await inTurn(async () => (open ? sync(next) : []));
      if (applying.wait !== false) await Promise.all(started);
    },
    async settled() {
      await Promise.all(starting);
    },
    async attachResource(serverId, uri, contextOptions = {}): Promise<McpContextResult> {
      const connection = requireEntry(serverId).connection;
      if (connection?.catalogs === undefined) {
        throw new Error(`MCP server "${serverId}" does not expose resources`);
      }
      const signal = boundedSignal(connection.config, contextOptions.signal);
      const contents = await connection.catalogs.resources.readResource(uri, signal);
      return renderResourceContext(
        serverId,
        uri,
        contents,
        contextBudget(connection, contextOptions.budgetTokens),
      );
    },
    async invokePrompt(serverId, name, args = {}, contextOptions = {}): Promise<McpContextResult> {
      const connection = requireEntry(serverId).connection;
      if (connection?.catalogs === undefined) {
        throw new Error(`MCP server "${serverId}" does not expose prompts`);
      }
      const signal = boundedSignal(connection.config, contextOptions.signal);
      const prompt = await connection.catalogs.prompts.getPrompt(name, args, signal);
      return renderPromptContext(
        serverId,
        name,
        prompt,
        contextBudget(connection, contextOptions.budgetTokens),
      );
    },
    logs(serverId?: string, limit = 20): McpRuntimeLog[] {
      const count = Math.max(1, limit);
      return entries
        .filter((entry) => serverId === undefined || entry.id === serverId)
        .flatMap((entry) =>
          (entry.connection?.logs ?? []).slice(-count).map((message) => ({
            server: entry.id,
            message,
          })),
        )
        .slice(-count);
    },
    async close(): Promise<void> {
      open = false;
      for (const entry of entries) await remove(entry);
      if (ownsBroker) broker.close();
    },
  };

  const started = await sync(servers);
  if (options.wait !== false) await Promise.all(started);
  return runtime;
}
