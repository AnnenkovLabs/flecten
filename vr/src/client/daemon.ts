import { z } from "zod";
import { RemoteProjectSchema } from "../../../shared/remote";
import { resumable, type SocketLike } from "./socket";
import type { Transport } from "./types";

const Workspace = z.object({ workspace: z.object({ id: z.string() }) });
const Projects = z.object({ projects: z.array(RemoteProjectSchema) });

async function request(path: string, init: RequestInit = {}): Promise<Response> {
  return fetch(path, { ...init, credentials: "same-origin", signal: AbortSignal.timeout(30000) });
}

async function ok(response: Response): Promise<unknown> {
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.json();
}

const post = (body: unknown): RequestInit => ({
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});

/** Flecten's remote listener, on the same origin as this page. */
export function daemonTransport(): Transport {
  return {
    async paired() {
      const response = await request("/api/session");
      if (response.status === 401) return false;
      await ok(response);
      return true;
    },
    async pair(code) {
      await ok(await request("/api/pair", post({ code, label: "VR headset", layout: "browser" })));
    },
    async projects() {
      return Projects.parse(await ok(await request("/api/projects"))).projects;
    },
    async connect(project, handlers) {
      const open = async (): Promise<string> =>
        Workspace.parse(
          await ok(
            await request(
              "/api/workspaces",
              post({ cwd: project.path, projectless: project.projectless }),
            ),
          ),
        ).workspace.id;
      let id = await open();
      const link = resumable(
        {
          create(after) {
            const url = new URL(`/api/workspaces/${encodeURIComponent(id)}/socket`, location.href);
            url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
            if (after) url.searchParams.set("after", after);
            return new WebSocket(url, "flecten.v1") as SocketLike;
          },
          async before() {
            if ((await request("/api/session")).status === 401) {
              handlers.state("unpaired");
              throw new Error("unpaired");
            }
            id = await open();
          },
        },
        handlers,
      );
      return {
        ...link,
        picture: (sessionId, attachmentId) =>
          `/api/workspaces/${encodeURIComponent(id)}/protocol/flecten-media/session?${new URLSearchParams({ sessionId, id: attachmentId })}`,
      };
    },
  };
}
