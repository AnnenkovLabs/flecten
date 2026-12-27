import { z } from "zod";
import { RemoteSessionSchema } from "../../../../shared/remote";
import { t } from "../i18n.svelte";
import { remote } from "./state.svelte";

export class RemoteError extends Error {
  constructor(readonly status: number) {
    super(t("Connection error"));
  }
}

export async function request(path: string, init: RequestInit = {}, limit = 30000) {
  const timeout = AbortSignal.timeout(limit);
  const response = await fetch(path, {
    ...init,
    credentials: "same-origin",
    signal: init.signal ? AbortSignal.any([timeout, init.signal]) : timeout,
  });
  if (!response.ok) {
    if (response.status === 401 && remote.session && path !== "/api/pair") {
      remote.disconnected = true;
      remote.session = null;
    }
    throw new RemoteError(response.status);
  }
  return response;
}

export function json(method: string, data: unknown): RequestInit {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(data) };
}

export async function session() {
  return RemoteSessionSchema.parse(await (await request("/api/session")).json());
}

const workspace = z.object({
  id: z.string(),
  cwd: z.string(),
  projectless: z.boolean(),
  location: z.string().optional(),
  state: z.string(),
  bootCursor: z.number(),
});
export type Workspace = z.infer<typeof workspace>;

/** `location` is an added computer, which also knows whether its folder is a project. */
export async function openWorkspace(cwd: string, projectless?: boolean, location?: string) {
  const response = await request("/api/workspaces", json("POST", { cwd, projectless, location }));
  return z.object({ workspace }).parse(await response.json()).workspace;
}
