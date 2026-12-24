import { z } from "zod";
import { ComputerIdSchema } from "../../../shared/computers";
import { addProject } from "../../../shared/project-index.cjs";
import {
  REMOTE_UPLOAD_MAX_BYTES,
  RemoteAnswerSchema,
  RemoteDeviceSchema,
  type RemoteProject,
  RemotePushSubscriptionSchema,
  type RemoteSession,
} from "../../../shared/remote";
import { savedProjects } from "../../app/project-list";
import type { Computers } from "../../computers/computers";
import { folders } from "../../computers/folders";
import { CHUNK } from "../../computers/move-files";
import { movesRoute } from "../../computers/move-peer";
import { type PortSocketData, portSockets, portsRoute } from "../../computers/ports";
import type { ComputerSocketData, Presence } from "../../computers/presence";
import { ProofRequestSchema, prover } from "../../computers/proof";
import type { LinkData, LinkHub } from "../../server/hub";
import { MAX_COMMAND_BYTES } from "../command-check";
import { allow, body, notFound, type WorkspaceContext, workspaceAction } from "../http";
import { DaemonError, json, problem, problemOf } from "../problem";
import { OpenWorkspaceSchema } from "../schema";
import { type SocketData, socketHandlers } from "../socket";
import { cookie, type Devices } from "./devices";
import { protocol, ui, upload } from "./files";
import { type GitHubHook, receiveWebhook } from "./github";
import type { Notifications } from "./notifications";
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
  presence: Presence;
  notifications: Notifications;
  /** The added computers, which a phone or a browser reaches through this one. */
  computers?: (() => Computers | undefined) | undefined;
  uiDir: string | undefined;
  /** Present only in server mode: the one place a computer's link arrives. */
  link?: LinkHub | undefined;
  /** Present only in server mode: where GitHub sends webhooks. */
  github?: GitHubHook | undefined;
}

type ListenerData = SocketData | LinkData | ComputerSocketData | PortSocketData | ShareData;
const Project = z.object({ path: z.string().min(1).max(4096) });

export function listen(context: ListenerOptions) {
  const { devices, profile, storage, registry, presence } = context;
  const { lan, port } = storage.config;
  const share = shareSockets(devices);
  const prove = prover();

  const noChain = () => new DaemonError(403, "project_forbidden", "added computers do not chain");

  /** A folder that an added computer lists, opened here to be worked on there. */
  function openAway(device: Device, input: z.infer<typeof OpenWorkspaceSchema>) {
    if (device.kind === "computer") throw noChain();
    const { cwd, location, projectless } = input;
    const connection = [...(context.computers?.()?.connections() ?? [])].find(
      (entry) => entry.saved.id === location,
    );
    const folder = connection?.projects.find((project) => project.path === cwd);
    const scratch = folder?.projectRoot === null;
    if (!folder || (projectless !== undefined && projectless !== scratch))
      throw new DaemonError(403, "project_forbidden", "select a folder that computer lists");
    return registry.open({ cwd, projectless: scratch, location });
  }

  async function api(
    request: Request,
    server: Bun.Server<ListenerData>,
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
      case "computer": {
        if (device.kind !== "computer")
          throw new DaemonError(401, "unauthenticated", "a linked computer is required");
        if (rest.length) throw notFound();
        if (id === "moves")
          return movesRoute(
            request,
            profile,
            [action, scheme],
            () => presence.refresh(),
            async (cwd) => {
              const open = registry.list().find((entry) => entry.cwd === cwd && !entry.location);
              if (open) await registry.close(open.id, true);
            },
          );
        if (scheme) throw notFound();
        if (id === "ports")
          return portsRoute(request, server as Bun.Server<unknown>, action, {
            profile,
            own: port,
            deviceId: device.id,
            renew,
          });
        if (action) throw notFound();
        if (id === "folders") {
          allow(request, "GET");
          const path = url.searchParams.get("path");
          const parsed = Project.shape.path.nullable().safeParse(path);
          if (!parsed.success)
            throw new DaemonError(422, "invalid_workspace", "Cannot read the folder.");
          return json(await folders(parsed.data ?? undefined));
        }
        if (id === "projects") {
          allow(request, "POST");
          const { path } = await parseBody(request, Project);
          let project: { path: string; name: string };
          try {
            project = addProject(profile, path);
          } catch {
            throw new DaemonError(422, "invalid_workspace", "Cannot remember the folder.");
          }
          presence.refresh();
          return json({ project: { path: project.path, name: project.name } });
        }
        if (id) throw notFound();
        allow(request, "GET");
        if (request.headers.get("upgrade")?.toLowerCase() !== "websocket")
          return problem(426, "upgrade_required", "this endpoint speaks WebSocket", {
            upgrade: "websocket",
          });
        const data: ComputerSocketData = { computer: { deviceId: device.id } };
        const upgraded = server.upgrade(request, {
          data,
          ...(renew ? { headers: { "set-cookie": renew } } : {}),
        });
        return upgraded ? undefined : problem(400, "upgrade_failed", "WebSocket upgrade failed");
      }
      case "answer":
        allow(request, "POST");
        if (device.kind === "computer") throw noChain();
        server.timeout(request, 60);
        await context.notifications.approvals.answer(
          registry,
          await parseBody(request, RemoteAnswerSchema),
        );
        return json({ ok: true });
      case "projects":
        allow(request, "GET");
        return json({ projects: projects(profile, registry.list().find((w) => w.lines)?.cwd) });
      case "workspaces": {
        if (!id) {
          allow(request, "GET", "POST");
          if (request.method === "GET") {
            const workspaces = registry.list();
            // A computer that added this one sees nothing of the computers added here.
            return json({
              workspaces:
                device.kind === "computer"
                  ? workspaces.filter((w) => !ComputerIdSchema.safeParse(w.location).success)
                  : workspaces,
            });
          }
          const input = await parseBody(request, OpenWorkspaceSchema);
          if (ComputerIdSchema.safeParse(input.location).success)
            return json({ workspace: openAway(device, input).info() });
          const project = projects(profile, registry.list().find((w) => w.lines)?.cwd).find(
            (project) => project.path === input.cwd,
          );
          if (
            !project ||
            (input.projectless !== undefined && input.projectless !== project.projectless)
          )
            throw new DaemonError(403, "project_forbidden", "select a saved project");
          // A client's location counts only for a saved project that itself lives somewhere.
          const placed = savedProjects(profile).remembered.some(
            (entry) => entry.path === project.path && entry.location,
          );
          return json({
            workspace: registry
              .open({
                cwd: project.path,
                projectless: project.projectless,
                ...(placed && input.location ? { location: input.location } : {}),
              })
              .info(),
          });
        }
        const workspace = registry.get(id);
        if (!workspace) throw new DaemonError(404, "workspace_not_found", "no such workspace");
        const away = ComputerIdSchema.safeParse(workspace.location).success;
        if (away && device.kind === "computer") throw noChain();
        // Uploads and pictures of a folder elsewhere live on that computer.
        if (away && (action === "uploads" || action === "protocol")) {
          const computers = context.computers?.();
          if (!computers) throw notFound();
          server.timeout(request, 0);
          return computers.proxy(workspace, request, url.pathname.split("/").slice(4).join("/"));
        }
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
  return Bun.serve<ListenerData>({
    hostname: lan ? "0.0.0.0" : "127.0.0.1",
    port,
    idleTimeout: 30,
    maxRequestBodySize: REMOTE_UPLOAD_MAX_BYTES + 1,
    websocket: {
      ...sockets,
      open(ws) {
        if ("port" in ws.data) {
          ws.data.connection = devices.connect(ws.data.deviceId, () =>
            ws.close(1008, "device disconnected"),
          );
          portSockets.open(ws as Bun.ServerWebSocket<PortSocketData>);
        } else if ("computer" in ws.data) {
          ws.data.connection = devices.connect(ws.data.computer.deviceId, () =>
            ws.close(1008, "device disconnected"),
          );
          presence.open(ws as Bun.ServerWebSocket<ComputerSocketData>);
        } else if ("link" in ws.data) link?.open(ws as Bun.ServerWebSocket<LinkData>);
        else if ("share" in ws.data) share.open(ws as Bun.ServerWebSocket<ShareData>);
        else sockets.open?.(ws as Bun.ServerWebSocket<SocketData>);
      },
      message(ws, raw) {
        if ("port" in ws.data) portSockets.message(ws as Bun.ServerWebSocket<PortSocketData>, raw);
        else if ("computer" in ws.data)
          presence.message(ws as Bun.ServerWebSocket<ComputerSocketData>, raw);
        else if ("link" in ws.data) return link?.message(ws as Bun.ServerWebSocket<LinkData>, raw);
        else if ("share" in ws.data) share.message(ws as Bun.ServerWebSocket<ShareData>, raw);
        else sockets.message?.(ws as Bun.ServerWebSocket<SocketData>, raw);
      },
      drain(ws) {
        if ("workspace" in ws.data) sockets.drain?.(ws as Bun.ServerWebSocket<SocketData>);
      },
      close(ws, code, reason) {
        if ("port" in ws.data) portSockets.close(ws as Bun.ServerWebSocket<PortSocketData>);
        else if ("computer" in ws.data) {
          ws.data.connection?.detach();
          presence.close(ws as Bun.ServerWebSocket<ComputerSocketData>);
        } else if ("link" in ws.data) link?.close(ws as Bun.ServerWebSocket<LinkData>);
        else if ("share" in ws.data) share.close(ws as Bun.ServerWebSocket<ShareData>);
        else sockets.close?.(ws as Bun.ServerWebSocket<SocketData>, code, reason);
      },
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
        // Asked before the other computer sends its secret here, so there is no cookie yet.
        if (url.pathname === "/api/proof" && request.method === "POST") {
          const input = await parseBody(request, ProofRequestSchema);
          return json(prove(storage.devices, peer, input));
        }
        const auth = await devices.authenticate(request, secure);
        renew = auth.renew;
        const [, , resource, , action] = url.pathname.split("/");
        const limit =
          resource === "workspaces" && action === "uploads"
            ? REMOTE_UPLOAD_MAX_BYTES
            : resource === "computer"
              ? CHUNK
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
