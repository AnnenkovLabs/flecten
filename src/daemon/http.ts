import { randomUUID } from "node:crypto";
import { DAEMON_SUBPROTOCOL } from "../../shared/daemon-protocol.cjs";
import { isSessionId } from "../app/server-input";
import type { RequestGuard } from "./auth";
import { commandIssue, commandTimeout, isWireCommand, MAX_COMMAND_BYTES } from "./command-check";
import { DaemonError, json, problem, problemOf, rawJson } from "./problem";
import type { Connection } from "./remote/devices";
import type { DaemonHello } from "./schema";
import type { SocketData } from "./socket";
import { eventStream } from "./sse";
import type { Workspace } from "./workspace";
import type { WorkspaceRegistry } from "./workspaces";

export interface GatewayContext {
  guard: RequestGuard;
  flamewake?(request: Request, parts: string[]): Promise<Response>;
  remote?(request: Request, server: Server, parts: string[]): Promise<Response>;
  /** `/v1/server/*` and `/v1/link/*`: what only the daemon of a server or a linked computer knows. */
  server?(request: Request, parts: string[]): Promise<Response>;
  /** Uploads and protocol requests of folders on other computers. */
  computers?: {
    proxy(workspace: Workspace, request: Request, rest: string): Promise<Response>;
    led(input: unknown, signal: AbortSignal): Promise<Record<string, unknown>>;
  };
  registry: WorkspaceRegistry;
  epoch: string;
  hello(): DaemonHello;
  /** True once shutdown began: no new work is accepted. */
  stopping(): boolean;
  shutdown(): void;
  restart?(): Promise<void>;
  commandTimeoutMs: number;
  heartbeatMs?: number;
}

type Server = Bun.Server<SocketData>;
export type FetchHandler = (request: Request, server: Server) => Promise<Response | undefined>;

export function notFound(): DaemonError {
  return new DaemonError(404, "not_found", "no such resource");
}

export function allow(request: Request, ...methods: string[]): void {
  if (methods.includes(request.method)) return;
  throw new DaemonError(405, "method_not_allowed", `use ${methods.join(" or ")}`);
}

/** A JSON body. The explicit content type keeps cross-site form posts out even without CORS. */
export async function body(request: Request): Promise<unknown> {
  const type = request.headers.get("content-type")?.toLowerCase() ?? "";
  if (type !== "application/json" && !type.startsWith("application/json;")) {
    throw new DaemonError(415, "unsupported_media_type", "the body must be application/json");
  }
  try {
    const bytes = await request.bytes();
    if (bytes.length > MAX_COMMAND_BYTES)
      throw new DaemonError(413, "too_large", "request exceeds 4 MiB");
    return JSON.parse(new TextDecoder().decode(bytes));
  } catch (error) {
    if (error instanceof DaemonError) throw error;
    throw new DaemonError(400, "invalid_json", "the body is not valid JSON");
  }
}

interface RemoteStream {
  id: string;
  cookie: string | undefined;
  connect(close: () => void): Connection;
}

function upgrade(
  request: Request,
  server: Server,
  url: URL,
  workspace: Workspace,
  epoch: string,
  remote?: RemoteStream,
): Response | undefined {
  if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") {
    return problem(426, "upgrade_required", "this endpoint speaks WebSocket", {
      upgrade: "websocket",
    });
  }
  const clientId = url.searchParams.get("client") ?? remote?.id ?? `ws-${randomUUID()}`;
  if (!isSessionId(clientId)) {
    throw new DaemonError(422, "invalid_client", "client must be letters, digits, _ or -");
  }
  const after = url.searchParams.get("after");
  const offered = (request.headers.get("sec-websocket-protocol") ?? "")
    .split(",")
    .map((name) => name.trim());
  // Never echo the bearer subprotocol: the answer names only the protocol version.
  const headers: Record<string, string> = {};
  if (offered.includes(DAEMON_SUBPROTOCOL)) headers["sec-websocket-protocol"] = DAEMON_SUBPROTOCOL;
  if (remote?.cookie) headers["set-cookie"] = remote.cookie;
  const upgraded = server.upgrade(request, {
    data: {
      workspace,
      clientId,
      epoch,
      ...(remote ? { connect: remote.connect } : {}),
      ...(after === null ? {} : { after }),
    },
    ...(Object.keys(headers).length ? { headers } : {}),
  });
  return upgraded ? undefined : problem(400, "upgrade_failed", "WebSocket upgrade failed");
}

/**
 * The one HTTP surface of the daemon. Every request is authenticated before it is routed;
 * commands, events and sockets of a workspace carry the same JSON documents the sidecar
 * pipe carries, so the three transports cannot drift apart.
 */
export function createFetchHandler(context: GatewayContext): FetchHandler {
  const route = async (request: Request, server: Server): Promise<Response | undefined> => {
    const url = new URL(request.url);
    const parts = url.pathname.split("/").filter((part) => part.length > 0);
    const [version, resource, id, action] = parts;
    const deep = resource === "workspaces" && action === "protocol";
    if (version !== "v1" || parts.length < 2 || (parts.length > 4 && !deep)) throw notFound();
    if (resource === "remote" && context.remote) return context.remote(request, server, parts);
    if ((resource === "server" || resource === "link") && context.server) {
      // A call to a linked computer may outlast the listener's idle timeout.
      if (id === "calls") server.timeout(request, 0);
      return context.server(request, parts);
    }
    if (resource === "computers" && id === "led" && context.computers) {
      allow(request, "POST");
      // Carrying code to a slow computer outlasts the listener's idle timeout.
      server.timeout(request, 0);
      return json(await context.computers.led(await body(request), request.signal));
    }
    if (resource === "hello" && parts.length === 2) {
      allow(request, "GET");
      return json(context.hello());
    }
    if (resource === "shutdown" && parts.length === 2) {
      allow(request, "POST");
      if (context.stopping()) throw new DaemonError(503, "shutting_down", "the daemon is stopping");
      context.shutdown();
      return json({ ok: true }, 202);
    }
    if (resource === "restart" && parts.length === 2 && context.restart) {
      allow(request, "POST");
      await context.restart();
      return json({ ok: true }, 202);
    }
    if (resource === "flamewake" && context.flamewake) return context.flamewake(request, parts);
    if (resource !== "workspaces") throw notFound();
    if (context.stopping()) {
      throw new DaemonError(503, "shutting_down", "the daemon is stopping");
    }
    if (parts.length === 2) {
      allow(request, "GET", "POST");
      if (request.method === "GET") return json({ workspaces: context.registry.list() });
      return json({ workspace: context.registry.open(await body(request)).info() });
    }
    const workspace = context.registry.get(id ?? "");
    if (workspace === undefined) {
      throw new DaemonError(404, "workspace_not_found", "no such workspace");
    }
    if (parts.length === 3) {
      allow(request, "DELETE");
      await context.registry.close(workspace.id);
      return json({ ok: true });
    }
    if (action === "uploads" || action === "protocol") {
      if (!context.computers) throw notFound();
      server.timeout(request, 0);
      const rest = url.pathname.split("/").slice(4).join("/");
      return context.computers.proxy(workspace, request, rest);
    }
    return workspaceAction(context, request, server, url, workspace, action);
  };

  return async (request, server) => {
    const refusal = context.guard.check(request);
    if (refusal !== null) return refusal;
    try {
      return await route(request, server);
    } catch (error) {
      return problemOf(error);
    }
  };
}

export type WorkspaceContext = Pick<
  GatewayContext,
  "registry" | "epoch" | "commandTimeoutMs" | "heartbeatMs" | "hello" | "stopping"
>;

export async function workspaceAction(
  context: WorkspaceContext,
  request: Request,
  server: Server,
  url: URL,
  workspace: Workspace,
  action: string | undefined,
  remote?: RemoteStream,
) {
  if (action === "commands") {
    allow(request, "POST");
    const command = await body(request);
    if (!isWireCommand(command)) {
      const issue = commandIssue(command);
      throw new DaemonError(422, "invalid_command", issue?.message ?? "invalid command");
    }
    server.timeout(request, 0);
    const client = remote ? undefined : (url.searchParams.get("client") ?? undefined);
    const timeout = commandTimeout(command.type, context.commandTimeoutMs);
    return rawJson(await workspace.request(command, timeout, client));
  }
  if (action === "events") {
    allow(request, "GET");
    server.timeout(request, 0);
    const after = request.headers.get("last-event-id") ?? url.searchParams.get("after");
    const client = url.searchParams.get("client") ?? remote?.id;
    if (client !== undefined && !isSessionId(client))
      throw new DaemonError(422, "invalid_client", "invalid stream client");
    return eventStream(
      workspace,
      context.epoch,
      after ?? undefined,
      request.signal,
      context.heartbeatMs,
      client,
      remote?.connect,
    );
  }
  if (action === "socket") {
    allow(request, "GET");
    return upgrade(request, server, url, workspace, context.epoch, remote);
  }
  throw notFound();
}
