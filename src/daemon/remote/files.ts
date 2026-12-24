import { createHash, randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { realpath, rename, stat, utimes } from "node:fs/promises";
import { dirname, extname, join, resolve, sep } from "node:path";
import { z } from "zod";
import { REMOTE_UPLOAD_MAX_BYTES } from "../../../shared/remote";
import { handleMcpAppProtocol } from "../../../shell/mcp-app-protocol.mjs";
import { handleSummaryProtocol } from "../../../shell/summary-protocol.mjs";
import { handleWorkspaceMedia } from "../../../shell/workspace-media.mjs";
import { resolveStateRoot } from "../../store/paths";
import { notFound } from "../http";
import { DaemonError, json } from "../problem";

function resourceRoot() {
  if (!Bun.isStandaloneExecutable) return resolve(import.meta.dir, "../../..");
  const resources = dirname(process.execPath);
  const unpacked = join(resources, "app.asar.unpacked");
  return existsSync(unpacked) ? unpacked : dirname(resources);
}

const root = resourceRoot();
const mimeTypes: Readonly<Record<string, string>> = {
  ".wasm": "application/wasm",
  ".onnx": "application/octet-stream",
  ".mjs": "text/javascript; charset=utf-8",
};

export async function ui(pathname: string, dir = process.env.FLECTEN_UI_DIR) {
  if (pathname === "/vr") return new Response(null, { status: 308, headers: { location: "/vr/" } });
  const directory = await realpath(dir || join(root, "ui/dist")).catch(() => null);
  if (!directory) return new Response("Flecten UI is unavailable", { status: 503 });
  const path = await realpath(join(directory, decodeURIComponent(pathname))).catch(() => null);
  let file = join(directory, "index.html");
  if (path?.startsWith(directory + sep)) {
    const kind = await stat(path);
    if (kind.isFile()) {
      file = path;
    } else if (kind.isDirectory()) {
      const index = await realpath(join(path, "index.html")).catch(() => null);
      if (index?.startsWith(directory + sep) && (await stat(index)).isFile()) file = index;
    }
  }
  const asset = Bun.file(file);
  if (!(await asset.exists())) return new Response("Flecten UI is unavailable", { status: 503 });
  const cache = file.startsWith(join(directory, "assets") + sep)
    ? "public, max-age=31536000, immutable"
    : "no-cache";
  return new Response(asset, {
    headers: { "cache-control": cache, "content-type": mimeTypes[extname(file)] ?? asset.type },
  });
}

export function protocol(
  request: Request,
  cwd: string,
  scheme: string | undefined,
  rest: string[],
) {
  const known =
    scheme === "flecten-summary" || scheme === "flecten-media" || scheme === "flecten-app";
  if (!known || !rest[0]) throw notFound();
  const target = new Request(`${scheme}://${rest.join("/")}${new URL(request.url).search}`, {
    headers: request.headers,
  });
  // Here a widget would share the origin of the app, so its frame stays without one.
  if (scheme === "flecten-app") return handleMcpAppProtocol(target, { sameOrigin: false });
  return scheme === "flecten-summary"
    ? handleSummaryProtocol(target, join(root, "shell"))
    : handleWorkspaceMedia(target, cwd);
}

const FileName = z
  .string()
  .min(1)
  .max(120)
  .refine(
    (name) =>
      name !== "." && name !== ".." && !["/", "\\", "\0"].some((char) => name.includes(char)),
  );

export async function upload(request: Request, cwd: string) {
  const header = request.headers.get("x-file-name") ?? "";
  let filename: string;
  try {
    filename = decodeURIComponent(header);
  } catch {
    filename = header;
  }
  const name = FileName.safeParse(filename);
  if (!name.success || !request.headers.get("content-type"))
    throw new DaemonError(422, "invalid_upload", "expected file name and content type");
  const data = await request.bytes();
  if (data.length > REMOTE_UPLOAD_MAX_BYTES)
    throw new DaemonError(413, "too_large", "upload exceeds 25 MiB");
  const folder = join(resolveStateRoot(cwd), "remote-uploads");
  // Sent again, the same file is the same copy. Nothing is removed: chats read it from here later.
  const hash = createHash("sha256").update(data).digest("hex").slice(0, 32);
  const path = join(folder, `${hash}-${name.data}`);
  if ((await stat(path).catch(() => undefined))?.size === data.length) {
    const now = new Date();
    await utimes(path, now, now);
  } else {
    // Under another name first, so a copy cut short is never taken for the file.
    const part = join(folder, `.${randomUUID()}.part`);
    await Bun.write(part, data, { createPath: true });
    await rename(part, path);
  }
  return json({ path });
}
