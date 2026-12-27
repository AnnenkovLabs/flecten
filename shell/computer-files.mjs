import { readFile } from "node:fs/promises";
import { z } from "zod";
import { REMOTE_UPLOAD_MAX_BYTES } from "../shared/remote.ts";
import { attachmentMime } from "./attachments.mjs";
import { handleWorkspaceMedia } from "./workspace-media.mjs";

const UploadReply = z.object({ path: z.string().min(1) });
const UploadProblem = z.object({ detail: z.string() });
const REQUEST_TIMEOUT_MS = 120_000;
const MAX_UPLOADS = 200;

/** Why a file stayed here. The interface words `reason`; `detail` is what the computer answered. */
class Unsent extends Error {
  constructor(reason, detail) {
    super(detail ?? reason);
    this.reason = reason;
    this.detail = detail;
  }
}

function isComputer(location) {
  return location != null && location !== "server";
}

function workspaceRoute(record, id) {
  return `${record.url}/v1/workspaces/${encodeURIComponent(id)}`;
}

export function computerFiles({ record, workspace, personal }) {
  const uploads = new Map();

  return {
    async upload(file) {
      const { location, id } = workspace();
      if (!isComputer(location)) return file;
      if (file.kind === "folder") throw new Unsent("folder");
      if (file.size > REMOTE_UPLOAD_MAX_BYTES) throw new Unsent("too-large");
      if (!id) throw new Unsent("unreachable");
      const host = await record();
      const signal = AbortSignal.timeout(REQUEST_TIMEOUT_MS);
      const body = await readFile(file.path, { signal }).catch(() => {
        throw new Unsent("unreadable");
      });
      if (body.length > REMOTE_UPLOAD_MAX_BYTES) throw new Unsent("too-large");
      const response = await fetch(`${workspaceRoute(host, id)}/uploads`, {
        method: "POST",
        headers: {
          authorization: `Bearer ${host.token}`,
          "content-type": attachmentMime(file.name),
          "x-file-name": encodeURIComponent(file.name),
        },
        body,
        signal,
      });
      const reply = await response.json().catch(() => null);
      if (!response.ok) {
        const problem = UploadProblem.safeParse(reply).data;
        throw new Unsent("refused", problem?.detail ?? `HTTP ${response.status}`);
      }
      const { path } = UploadReply.parse(reply);
      uploads.set(path, file.path);
      if (uploads.size > MAX_UPLOADS) uploads.delete(uploads.keys().next().value);
      return { ...file, path };
    },

    local(path) {
      return uploads.get(path);
    },

    async media(request) {
      const { cwd, location, id } = workspace();
      if (!isComputer(location)) return handleWorkspaceMedia(request, cwd, personal?.());
      if (!id) return new Response("The remote workspace is not open.", { status: 503 });
      const host = await record();
      const url = new URL(request.url);
      const range = request.headers.get("range");
      // Electron gives this scheme a "/" path; the browser client sends none.
      const path = url.pathname === "/" ? "" : url.pathname;
      // Only the wait for the answer is bounded: a long video streams for as long as it plays.
      const late = new AbortController();
      const timer = setTimeout(() => late.abort(), REQUEST_TIMEOUT_MS);
      try {
        return await fetch(`${workspaceRoute(host, id)}/protocol/flecten-media/${url.host}${path}${url.search}`, {
          headers: { authorization: `Bearer ${host.token}`, ...(range === null ? {} : { range }) },
          signal: AbortSignal.any([request.signal, late.signal]),
        });
      } finally {
        clearTimeout(timer);
      }
    },
  };
}
