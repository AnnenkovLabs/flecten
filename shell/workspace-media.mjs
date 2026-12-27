import { createReadStream } from "node:fs";
import { lstat, open, realpath, stat } from "node:fs/promises";
import { extname, isAbsolute, join, relative, resolve } from "node:path";
import { Readable } from "node:stream";

const PROTECTED_ROOTS = new Set([".git", ".flecten", ".liquid", ".flecten-migration"]);
const SESSION_ID_RE = /^[A-Za-z0-9_-]{1,200}$/;
const ATTACHMENT_ID_RE = /^[a-f0-9]{64}$/;
const MAX_SESSION_IMAGE_BYTES = 15 * 1024 * 1024;

const MEDIA_MIME = {
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".gif": "image/gif",
  ".webp": "image/webp",
  ".avif": "image/avif",
  ".bmp": "image/bmp",
  ".ico": "image/x-icon",
  ".svg": "image/svg+xml",
  ".pdf": "application/pdf",
  ".mp4": "video/mp4",
  ".m4v": "video/mp4",
  ".webm": "video/webm",
  ".mov": "video/quicktime",
  ".ogv": "video/ogg",
  ".mkv": "video/x-matroska",
  ".mp3": "audio/mpeg",
  ".wav": "audio/wav",
  ".ogg": "audio/ogg",
  ".flac": "audio/flac",
  ".m4a": "audio/mp4",
  ".aac": "audio/aac",
  ".opus": "audio/opus",
  ".weba": "audio/webm",
};

function isInsideRoot(root, target) {
  const rel = relative(root, target);
  if (rel === "") return true;
  return !rel.startsWith("..") && !isAbsolute(rel);
}

function isProtected(root, target) {
  const rel = relative(root, target).replaceAll("\\", "/");
  const top = rel.split("/")[0] ?? "";
  return PROTECTED_ROOTS.has(process.platform === "win32" ? top.toLowerCase() : top);
}

async function detectFallbackMime(target) {
  let handle;
  try {
    handle = await open(target, "r");
    const buffer = Buffer.alloc(16);
    const { bytesRead } = await handle.read(buffer, 0, 16, 0);
    if (bytesRead >= 5 && buffer.subarray(0, 5).toString("ascii") === "%PDF-") {
      return "application/pdf";
    }
    if (
      bytesRead >= 4 &&
      buffer[0] === 0x89 &&
      buffer[1] === 0x50 &&
      buffer[2] === 0x4e &&
      buffer[3] === 0x47
    ) {
      return "image/png";
    }
    if (bytesRead >= 3 && buffer[0] === 0xff && buffer[1] === 0xd8 && buffer[2] === 0xff) {
      return "image/jpeg";
    }
    if (bytesRead >= 6 && buffer.subarray(0, 4).toString("ascii") === "GIF8") {
      return "image/gif";
    }
    if (
      bytesRead >= 12 &&
      buffer.subarray(0, 4).toString("ascii") === "RIFF" &&
      buffer.subarray(8, 12).toString("ascii") === "WEBP"
    ) {
      return "image/webp";
    }
    if (
      bytesRead >= 12 &&
      buffer.subarray(4, 8).toString("ascii") === "ftyp" &&
      ["avif", "avis"].includes(buffer.subarray(8, 12).toString("ascii"))
    ) {
      return "image/avif";
    }
    return null;
  } catch {
    return null;
  } finally {
    await handle?.close();
  }
}

function parseByteRange(header, size) {
  if (!header || !header.startsWith("bytes=")) return null;
  const spec = header.slice("bytes=".length).split(",")[0]?.trim() ?? "";
  const dash = spec.indexOf("-");
  if (dash < 0) return null;
  const startRaw = spec.slice(0, dash).trim();
  const endRaw = spec.slice(dash + 1).trim();
  let start;
  let end;
  if (startRaw === "") {
    const suffix = Number(endRaw);
    if (!Number.isInteger(suffix) || suffix <= 0) return { invalid: true };
    start = Math.max(0, size - suffix);
    end = size - 1;
  } else {
    start = Number(startRaw);
    end = endRaw === "" ? size - 1 : Number(endRaw);
    if (!Number.isInteger(start) || !Number.isInteger(end)) return { invalid: true };
  }
  if (size === 0 || start < 0 || start >= size || end < start) return { invalid: true };
  return { invalid: false, start, end: Math.min(end, size - 1) };
}

async function handleSessionMedia(method, url, getWorkspaceRoot) {
  const sessionId = url.searchParams.get("sessionId") ?? "";
  const id = url.searchParams.get("id") ?? "";
  if (!SESSION_ID_RE.test(sessionId) || !ATTACHMENT_ID_RE.test(id)) {
    return new Response("Bad request", { status: 400 });
  }
  const cwd = typeof getWorkspaceRoot === "function" ? getWorkspaceRoot() : getWorkspaceRoot;
  if (!cwd) return new Response("Not found", { status: 404 });

  const stateEnv = process.env.FLECTEN_STATE_DIR?.trim();
  const stateRoot = stateEnv ? resolve(stateEnv) : join(cwd, ".flecten");
  const attachmentsDir = join(stateRoot, "sessions", sessionId, "attachments");
  const candidate = join(attachmentsDir, `${id}.bin`);

  let linkInfo;
  try {
    linkInfo = await lstat(candidate);
  } catch {
    return new Response("Not found", { status: 404 });
  }
  if (
    linkInfo.isSymbolicLink() ||
    !linkInfo.isFile() ||
    linkInfo.size === 0 ||
    linkInfo.size > MAX_SESSION_IMAGE_BYTES
  ) {
    return new Response("Not found", { status: 404 });
  }

  let dirReal;
  let targetReal;
  try {
    dirReal = await realpath(attachmentsDir);
    targetReal = await realpath(candidate);
  } catch {
    return new Response("Not found", { status: 404 });
  }
  if (!isInsideRoot(dirReal, targetReal)) {
    return new Response("Forbidden", { status: 403 });
  }

  const mime = await detectFallbackMime(targetReal);
  if (!mime || !mime.startsWith("image/")) {
    return new Response("Unsupported media type", { status: 415 });
  }

  const headers = {
    "content-type": mime,
    "cache-control": "private, max-age=3600",
    "x-content-type-options": "nosniff",
    "access-control-allow-origin": "*",
    "content-length": String(linkInfo.size),
  };
  const body = method === "HEAD" ? null : Readable.toWeb(createReadStream(targetReal));
  return new Response(body, { status: 200, headers });
}

/**
 * Streams validated workspace media (images, SVG, PDF, video, audio) with HTTP Range support
 * so the IDE can play videos, render PDFs natively, and zoom photos without IPC base64 overhead.
 */
export async function handleWorkspaceMedia(request, getWorkspaceRoot, personalRoot) {
  const method = request.method.toUpperCase();
  if (method !== "GET" && method !== "HEAD") {
    return new Response("Method not allowed", { status: 405 });
  }
  const url = new URL(request.url);
  if (url.host === "session") {
    return handleSessionMedia(method, url, getWorkspaceRoot);
  }
  if (url.host !== "workspace") {
    return new Response("Not found", { status: 404 });
  }
  const requestedPath = url.searchParams.get("path") ?? "";
  if (!requestedPath || requestedPath.length > 4096 || requestedPath.includes("\0")) {
    return new Response("Bad request", { status: 400 });
  }

  const cwd = typeof getWorkspaceRoot === "function" ? getWorkspaceRoot() : getWorkspaceRoot;
  // The personal Atlas lies outside every workspace, and only its pictures go out.
  const personal = personalRoot ? await realpath(personalRoot).catch(() => null) : null;
  if (!cwd && !personal) return new Response("Not found", { status: 404 });

  let root;
  let target;
  try {
    root = cwd ? await realpath(cwd) : null;
    target = await realpath(resolve(root ?? personal, requestedPath));
  } catch {
    return new Response("Not found", { status: 404 });
  }
  const own = !root || !isInsideRoot(root, target) || isProtected(root, target);
  if (own && !(personal && isInsideRoot(personal, target))) {
    return new Response("Forbidden", { status: 403 });
  }

  let info;
  try {
    info = await stat(target);
  } catch {
    return new Response("Not found", { status: 404 });
  }
  if (!info.isFile()) {
    return new Response("Not found", { status: 404 });
  }

  const ext = extname(target).toLowerCase();
  const mime = MEDIA_MIME[ext] ?? (await detectFallbackMime(target));
  if (!mime || (own && !mime.startsWith("image/"))) {
    return new Response("Unsupported media type", { status: 415 });
  }

  const headers = {
    "content-type": mime,
    "accept-ranges": "bytes",
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
  };
  if (mime === "image/svg+xml") {
    headers["content-security-policy"] = "sandbox";
  }

  const rangeHeader = request.headers.get("range");
  if (rangeHeader) {
    const parsed = parseByteRange(rangeHeader, info.size);
    if (parsed?.invalid) {
      return new Response("Range not satisfiable", {
        status: 416,
        headers: { "content-range": `bytes */${info.size}` },
      });
    }
    if (parsed) {
      const length = parsed.end - parsed.start + 1;
      const body =
        method === "HEAD"
          ? null
          : Readable.toWeb(createReadStream(target, { start: parsed.start, end: parsed.end }));
      return new Response(body, {
        status: 206,
        headers: {
          ...headers,
          "content-range": `bytes ${parsed.start}-${parsed.end}/${info.size}`,
          "content-length": String(length),
        },
      });
    }
  }

  const body = method === "HEAD" ? null : Readable.toWeb(createReadStream(target));
  return new Response(body, {
    status: 200,
    headers: {
      ...headers,
      "content-length": String(info.size),
    },
  });
}
