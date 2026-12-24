import { z } from "zod";
import {
  REMOTE_UPLOAD_MAX_BYTES,
  RemoteDeviceSchema,
  type RemoteProject,
  RemotePushSubscriptionSchema,
  type RemoteSession,
} from "../../../shared/remote";
import { savedProjects } from "../../app/project-list";
import type { LinkData, LinkHub } from "../../server/hub";
import { MAX_COMMAND_BYTES } from "../command-check";
import { allow, body, notFound, type WorkspaceContext, workspaceAction } from "../http";
import { DaemonError, json, problem, problemOf } from "../problem";
import { OpenWorkspaceSchema } from "../schema";
import { type SocketData, socketHandlers } from "../socket";
import { cookie, type Devices } from "./devices";
import { protocol, ui, upload } from "./files";
import { type GitHubHook, receiveWebhook } from "./github";
import { type ShareData, shareSockets } from "./share";
import type { Device, Storage } from "./storage";

const Pair = z.object({
  layout: z.enum(["phone", "browser"]).optional(),
  code: z.string(),
  kind: z.literal("computer").optional(),
  label: RemoteDeviceSchema.shape.label.optional(),
});

export async function parseBody<T>(request: Request, schema: z.ZodType<T>) {
  const parsed = schema.safeParse(await body(request));
  if (!parsed.success) throw new DaemonError(422, "invalid_remote", "invalid request body");
  return parsed.data;
}

function projects(profile: string, home?: string): (RemoteProject & { lines?: boolean })[] {
  const { remembered, scratch } = savedProjects(profile);
  return [
    ...(home ? [{ path: home, name: "Lines", projectless: false, lines: true }] : []),
    ...remembered
      .filter((p) => p.path !== home)
      .map(({ path, name }) => ({ path, name, projectless: false })),
    { path: scratch, name: "", projectless: true },
  ];
}

function origin(request: Request, peer: string) {
  const headers = request.headers;
  const local = peer === "127.0.0.1" || peer === "::1" || peer === "::ffff:127.0.0.1";
  const host = (local ? headers.get("x-forwarded-host") : null) ?? headers.get("host");
  if (request.method !== "GET" || headers.get("upgrade")?.toLowerCase() === "websocket") {
    const source = URL.parse(headers.get("origin") ?? "");
    if (!source || source.host !== host)
      throw new DaemonError(403, "origin_forbidden", "expected a matching origin");
  }
  return local && headers.get("x-forwarded-proto") === "https";
}

export interface ListenerOptions extends WorkspaceContext {
  activity(device: "phone" | "browser" | "desktop"): void;
  profile: string;
  storage: Storage;
  devices: Devices;
  uiDir: string | undefined;
  /** Present only in server mode: the one place a computer's link arrives. */
  link?: LinkHub | undefined;
  /** Present only in server mode: where GitHub sends webhooks. */
  github?: GitHubHook | undefined;
}

type RemoteSocketData = SocketData | LinkData | ShareData;

export function listen(context: ListenerOptions) {
  const { devices, profile, storage, registry } = context;
  const { lan, port } = storage.config;
  const share = shareSockets(devices);

  async function api(
    request: Request,
    server: Bun.Server<RemoteSocketData>,
    url: URL,
    device: Device,
    secure: boolean,
    renew: string | undefined,
  ) {
    const [, , resource, id, action, scheme, ...rest] = url.pathname.split("/");
    switch (resource) {
      case "share":
        if (url.pathname !== "/api/share") throw notFound();
        allow(request, "GET");
        return share.upgrade(server as Bun.Server<unknown>, request, device.id, renew);
      case "session": {
        allow(request, "GET");
        const { version, protocolVersion, epoch } = context.hello();
        return json({
          device: devices.describe(device, device.id),
          daemon: { version, protocolVersion, epoch },
          vapidPublicKey: storage.secrets.vapid?.publicKey ?? null,
        } satisfies RemoteSession);
      }
      case "devices":
        if (!id) {
          allow(request, "GET");
          return json({ devices: devices.list(device.id) });
        }
        allow(request, "DELETE");
        await devices.revoke(id);
        return json({ ok: true });
      case "logout": {
        allow(request, "POST");
        await devices.revoke(device.id);
        const response = json({ ok: true });
        response.headers.set("set-cookie", cookie("", secure));
        return response;
      }
      case "push":
        allow(request, "PUT", "DELETE");
        await devices.push(
          device,
          request.method === "PUT"
            ? await parseBody(request, RemotePushSubscriptionSchema)
            : undefined,
        );
        return json({ ok: true });
      case "link": {
        allow(request, "GET");
        if (!context.link || device.kind !== "computer")
          throw new DaemonError(401, "unauthenticated", "a linked computer is required");
        const data: LinkData = { link: { deviceId: device.id } };
        const upgraded = (server as Bun.Server<unknown>).upgrade(request, {
          data,
          ...(renew ? { headers: { "set-cookie": renew } } : {}),
        });
        return upgraded ? undefined : problem(400, "upgrade_failed", "WebSocket upgrade failed");
      }
      case "projects":
        allow(request, "GET");
        return json({ projects: projects(profile, registry.list().find((w) => w.lines)?.cwd) });
      case "workspaces": {
        if (!id) {
          allow(request, "GET", "POST");
          if (request.method === "GET") return json({ workspaces: registry.list() });
          const input = await parseBody(request, OpenWorkspaceSchema);
          const project = projects(profile, registry.list().find((w) => w.lines)?.cwd).find(
            (project) => project.path === input.cwd,
          );
          if (
            !project ||
            (input.projectless !== undefined && input.projectless !== project.projectless)
          )
            throw new DaemonError(403, "project_forbidden", "select a saved project");
          return json({
            workspace: registry.open({ ...input, projectless: project.projectless }).info(),
          });
        }
        const workspace = registry.get(id);
        if (!workspace) throw new DaemonError(404, "workspace_not_found", "no such workspace");
        if (action === "protocol") {
          allow(request, "GET");
          return protocol(request, workspace.cwd, scheme, rest);
        }
        if (scheme) throw notFound();
        if (action === "uploads") {
          allow(request, "POST");
          return upload(request, workspace.cwd);
        }
        return workspaceAction(context, request, server, url, workspace, action, {
          id: device.id,
          cookie: renew,
          connect: (close) =>
            Object.assign(devices.connect(device.id, close), {
              activity: () => context.activity(device.layout ?? "phone"),
            }),
        });
      }
      default:
        throw notFound();
    }
  }

  const sockets = socketHandlers();
  const link = context.link;
  const isLink = (data: RemoteSocketData): data is LinkData => "link" in data;
  const isShare = (data: RemoteSocketData): data is ShareData => "share" in data;
  return Bun.serve<RemoteSocketData>({
    hostname: lan ? "0.0.0.0" : "127.0.0.1",
    port,
    idleTimeout: 30,
    maxRequestBodySize: REMOTE_UPLOAD_MAX_BYTES + 1,
    websocket: {
      ...sockets,
      open: (ws) =>
        isShare(ws.data)
          ? share.open(ws as Bun.ServerWebSocket<ShareData>)
          : isLink(ws.data)
            ? link?.open(ws as Bun.ServerWebSocket<LinkData>)
            : sockets.open?.(ws as Bun.ServerWebSocket<SocketData>),
      message: (ws, raw) =>
        isShare(ws.data)
          ? share.message(ws as Bun.ServerWebSocket<ShareData>, raw)
          : isLink(ws.data)
            ? link?.message(ws as Bun.ServerWebSocket<LinkData>, raw)
            : sockets.message?.(ws as Bun.ServerWebSocket<SocketData>, raw),
      drain: (ws) => {
        if (!isLink(ws.data) && !isShare(ws.data))
          sockets.drain?.(ws as Bun.ServerWebSocket<SocketData>);
      },
      close: (ws, code, reason) =>
        isShare(ws.data)
          ? share.close(ws as Bun.ServerWebSocket<ShareData>)
          : isLink(ws.data)
            ? link?.close(ws as Bun.ServerWebSocket<LinkData>)
            : sockets.close?.(ws as Bun.ServerWebSocket<SocketData>, code, reason),
    },
    async fetch(request, server) {
      let renew: string | undefined;
      let response: Response | undefined;
      try {
        const peer = server.requestIP(request)?.address ?? "";
        const url = new URL(request.url);
        // GitHub sends no cookie and no Origin: the signature is its credential.
        if (context.github && url.pathname === "/api/github/webhook")
          return await receiveWebhook(request, context.github);
        const secure = origin(request, peer);
        if (!url.pathname.startsWith("/api/")) {
          allow(request, "GET");
          return ui(url.pathname, context.uiDir);
        }
        if (context.stopping()) throw new DaemonError(503, "shutting_down", "daemon is stopping");
        if (url.pathname === "/api/pair" && request.method === "POST") {
          const input = await parseBody(request, Pair);
          const { device, value } = await devices.pair(
            peer,
            input.code,
            input.label,
            input.layout,
            input.kind,
          );
          response = json({ device });
          response.headers.set("set-cookie", cookie(value, secure));
          return response;
        }
        const auth = await devices.authenticate(request, secure);
        renew = auth.renew;
        const [, , resource, , action] = url.pathname.split("/");
        const limit =
          resource === "workspaces" && action === "uploads"
            ? REMOTE_UPLOAD_MAX_BYTES
            : MAX_COMMAND_BYTES;
        if (Number(request.headers.get("content-length")) > limit)
          throw new DaemonError(413, "too_large", "request exceeds size limit");
        response = await api(request, server, url, auth.device, secure, renew);
      } catch (error) {
        response = problemOf(error);
      }
      if (response && renew && !response.headers.has("set-cookie"))
        response.headers.set("set-cookie", renew);
      return response;
    },
    error: problemOf,
  });
}
