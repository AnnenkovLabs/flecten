import { z } from "zod";
import { allow, body, notFound } from "../daemon/http";
import { DaemonError, json } from "../daemon/problem";
import type { ServerHost } from "./host";
import type { LinkHub } from "./hub";
import type { LinkClient } from "./link-client";

export interface ServerRoutesOptions {
  /** Server mode: this daemon is a server. */
  server?: { host: ServerHost; hub(): LinkHub | undefined };
  /** Desktop mode: this daemon links to a server. */
  link?: {
    client: LinkClient;
    migrate(): Promise<void>;
    connect(url: string, code: string): Promise<void>;
    disconnect(): Promise<void>;
  };
}

const Command = z.object({ command: z.record(z.string(), z.unknown()) });

/**
 * `/v1/server/*` and `/v1/link/*` of the loopback API: how the runtimes, the CLI and Lines
 * reach what only the daemon knows. The bearer token guards them like the rest of `/v1`.
 */
export function serverRoutes(options: ServerRoutesOptions) {
  const refuse = (message: string) => new DaemonError(409, "command_refused", message);
  return async (request: Request, parts: string[]): Promise<Response> => {
    const [, resource, action] = parts;
    try {
      if (resource === "server") {
        const { server, link } = options;
        if (!action && request.method === "GET") {
          if (!server) throw notFound();
          return json(await server.host.state());
        }
        if (action === "computers") {
          allow(request, "GET");
          const hub = server?.hub();
          if (!hub) throw notFound();
          return json({ computers: hub.computers() });
        }
        allow(request, "POST");
        if (action === "calls") {
          const hub = server?.hub();
          if (!hub) throw notFound();
          const input = z
            .object({ project: z.string(), command: z.record(z.string(), z.unknown()) })
            .parse(await body(request));
          return json(await hub.call(input.project, input.command));
        }
        if (action !== "command") throw notFound();
        const { command } = Command.parse(await body(request));
        if (server && typeof command.type === "string" && command.type.startsWith("server."))
          return json({ value: await server.host.run(command) });
        if (link?.client.linked) return json({ value: await link.client.forward(command) });
        throw refuse("This computer is not linked to a server.");
      }
      const link = options.link;
      if (!link) throw notFound();
      if (!action) {
        allow(request, "GET", "POST", "DELETE");
        if (request.method === "POST") {
          const input = z.object({ url: z.string(), code: z.string() }).parse(await body(request));
          await link.connect(input.url, input.code);
        }
        if (request.method === "DELETE") await link.disconnect();
        return json(link.client.state());
      }
      if (action === "projects") {
        allow(request, "GET");
        const listed = link.client.online
          ? z
              .object({ projects: z.array(z.record(z.string(), z.unknown())) })
              .parse(await link.client.forward({ type: "projects.list" }))
          : undefined;
        if (listed) link.client.projects = listed.projects;
        return json({
          linked: link.client.linked,
          online: link.client.online,
          projects: link.client.projects,
        });
      }
      if (action === "shared") {
        allow(request, "PUT");
        await link.client.share(
          z.object({ paths: z.array(z.string()) }).parse(await body(request)).paths,
        );
        return json(link.client.state());
      }
      if (action === "migrate") {
        allow(request, "POST");
        await link.migrate();
        return json(link.client.state());
      }
      throw notFound();
    } catch (error) {
      if (error instanceof DaemonError) throw error;
      if (error instanceof z.ZodError)
        throw new DaemonError(422, "invalid_command", "invalid request body");
      throw refuse(error instanceof Error ? error.message : String(error));
    }
  };
}
