import {
  closeSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readFileSync,
  readSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, extname, join } from "node:path";
import { AUDIO_MIME, fileTypeFromPath, VIDEO_MIME } from "../shared/file-preview.ts";
import { REMOTE_UPLOAD_MAX_BYTES } from "../shared/remote.ts";

const IMAGE_EXTENSIONS = new Set([".png", ".jpg", ".jpeg", ".webp", ".gif", ".avif"]);
const IMAGE_MIME = {
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".gif": "image/gif",
  ".avif": "image/avif",
};
const DATA_URL_PREFIXES = [
  { prefix: "data:image/png;base64,", ext: ".png" },
  { prefix: "data:image/jpeg;base64,", ext: ".jpg" },
  { prefix: "data:image/webp;base64,", ext: ".webp" },
];
const CLIPBOARD_IMAGE_TYPES = [
  { mime: "image/png", ext: ".png" },
  { mime: "image/jpeg", ext: ".jpg" },
  { mime: "image/webp", ext: ".webp" },
  { mime: "image/gif", ext: ".gif" },
];
const MAX_READ_IMAGE_BYTES = 15 * 1024 * 1024;
const MAX_SAVE_IMAGE_BYTES = 10 * 1024 * 1024;
const SNIFF_BYTES = 8192;
const PREFIX = "flecten-images-";
const KEEP_MS = 30 * 24 * 60 * 60 * 1000;
let attachmentRoot = tmpdir();

export function attachmentMime(name) {
  return fileTypeFromPath(name)?.mime ?? "application/octet-stream";
}

function makeTempDir() {
  return mkdtempSync(join(attachmentRoot, PREFIX));
}

/**
 * Keeps pasted, edited and pathless dropped files in the profile: drafts, cards and queued
 * messages still name them after a restart.
 * shortcut: a file older than a month goes even if something names it; collect the names
 * from drafts and boards when that matters.
 */
export function keepAttachmentsIn(root, now = Date.now()) {
  try {
    mkdirSync(root, { recursive: true, mode: 0o700 });
    attachmentRoot = root;
    for (const name of readdirSync(root)) {
      if (!name.startsWith(PREFIX)) continue;
      const dir = join(root, name);
      if (now - statSync(dir).mtimeMs > KEEP_MS) rmSync(dir, { recursive: true, force: true });
    }
  } catch (error) {
    console.error(`[shell] attachment folder: ${error instanceof Error ? error.message : String(error)}`);
  }
}

function looksBinary(path) {
  const buffer = Buffer.alloc(SNIFF_BYTES);
  let fd;
  try {
    fd = openSync(path, "r");
    const read = readSync(fd, buffer, 0, SNIFF_BYTES, 0);
    return buffer.subarray(0, read).includes(0);
  } catch {
    return true;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/** Describes picked, dropped or pasted paths the way the composer chips need them. */
export function describePath(path) {
  try {
    const info = statSync(path);
    const name = basename(path) || path;
    if (info.isDirectory()) return { path, name, size: 0, kind: "folder" };
    const extension = extname(path).toLowerCase();
    if (IMAGE_EXTENSIONS.has(extension)) return { path, name, size: info.size, kind: "image" };
    const known = fileTypeFromPath(path)?.kind;
    if (known === "audio" || known === "video" || known === "pdf")
      return { path, name, size: info.size, kind: known };
    return { path, name, size: info.size, kind: looksBinary(path) ? "file" : "text" };
  } catch {
    return null;
  }
}

export function describePaths(paths) {
  if (!Array.isArray(paths)) return [];
  return paths
    .filter((path) => typeof path === "string" && path.length > 0)
    .slice(0, 50)
    .map(describePath)
    .filter((entry) => entry !== null);
}

/** Reads an attached image as a data URL for the in-app viewer and editor. */
export function readImageFile(path) {
  if (typeof path !== "string" || path.length === 0) return null;
  const extension = extname(path).toLowerCase();
  const mime = IMAGE_MIME[extension];
  if (!mime) return null;
  try {
    const info = statSync(path);
    if (!info.isFile() || info.size === 0 || info.size > MAX_READ_IMAGE_BYTES) return null;
    const buffer = readFileSync(path);
    return {
      dataUrl: `data:${mime};base64,${buffer.toString("base64")}`,
      mime,
      size: buffer.length,
    };
  } catch {
    return null;
  }
}

function sanitizeImageStem(baseName) {
  const raw = typeof baseName === "string" ? basename(baseName) : "";
  const dot = raw.lastIndexOf(".");
  const stem = (dot > 0 ? raw.slice(0, dot) : raw).slice(0, 48);
  let safe = "";
  for (const ch of stem) {
    const code = ch.charCodeAt(0);
    const ok =
      (code >= 48 && code <= 57) ||
      (code >= 65 && code <= 90) ||
      (code >= 97 && code <= 122) ||
      ch === "-" ||
      ch === "_";
    if (ok) safe += ch;
  }
  return safe || "image";
}

/** Saves an edited image into a private temporary file without mutating the original. */
export function saveEditedImageFile(dataUrl, baseName) {
  if (typeof dataUrl !== "string") return null;
  const match = DATA_URL_PREFIXES.find((entry) => dataUrl.startsWith(entry.prefix));
  if (!match) return null;
  const payload = dataUrl.slice(match.prefix.length);
  if (payload.length === 0) return null;
  const buffer = Buffer.from(payload, "base64");
  if (buffer.length === 0 || buffer.length > MAX_SAVE_IMAGE_BYTES) {
    throw new Error("Edited image exceeds the 10 MiB limit.");
  }
  const directory = makeTempDir();
  const name = `${sanitizeImageStem(baseName)}-edited${match.ext}`;
  const path = join(directory, name);
  writeFileSync(path, buffer, { mode: 0o600 });
  return { path, name, size: buffer.length, kind: "image" };
}

/** Keeps the contents of a dropped file that has no path of its own. */
export function saveDroppedFile(name, bytes) {
  if (typeof name !== "string" || !(bytes instanceof ArrayBuffer)) return null;
  if (bytes.byteLength > REMOTE_UPLOAD_MAX_BYTES) return null;
  // Both separators end a folder: the name comes from another app, perhaps of another system.
  const plain = name.slice(Math.max(name.lastIndexOf("/"), name.lastIndexOf("\\")) + 1).replaceAll("\0", "");
  const path = join(makeTempDir(), plain === "" || plain === "." || plain === ".." ? "file" : plain.slice(-120));
  writeFileSync(path, Buffer.from(bytes), { mode: 0o600 });
  return describePath(path);
}

/** Reads a supported image (PNG, JPEG, WebP, GIF, or native image) from the OS clipboard into a temp file. */
export async function pasteClipboardImage(clipboard) {
  const items = typeof clipboard.read === "function" ? await clipboard.read() : [];
  let matched = null;
  for (const item of items) {
    for (const candidate of CLIPBOARD_IMAGE_TYPES) {
      if (Array.isArray(item?.types) && item.types.includes(candidate.mime)) {
        matched = { item, ...candidate };
        break;
      }
    }
    if (matched) break;
  }
  if (!matched) {
    if (typeof clipboard.readImage === "function") {
      const native = clipboard.readImage();
      if (native && !native.isEmpty()) {
        const buffer = native.toPNG();
        if (buffer.length > MAX_SAVE_IMAGE_BYTES) {
          throw new Error("Clipboard image exceeds the 10 MiB limit.");
        }
        const directory = makeTempDir();
        const path = join(directory, "clipboard.png");
        writeFileSync(path, buffer, { mode: 0o600 });
        return { path, name: "clipboard.png", size: buffer.length, kind: "image" };
      }
    }
    return null;
  }
  const blob = await matched.item.getType(matched.mime);
  if (blob.size > MAX_SAVE_IMAGE_BYTES) throw new Error("Clipboard image exceeds the 10 MiB limit.");
  const directory = makeTempDir();
  const name = `clipboard${matched.ext}`;
  const path = join(directory, name);
  writeFileSync(path, Buffer.from(await blob.arrayBuffer()), { mode: 0o600 });
  return { path, name, size: statSync(path).size, kind: "image" };
}

const NOTHING = { files: [], failed: [] };

/** One file that cannot be sent never costs the others: both lists go back to the window. */
async function deliver(files, upload) {
  const results = await Promise.allSettled(files.map((file) => upload(file)));
  return {
    files: results.flatMap((result) => (result.status === "fulfilled" ? [result.value] : [])),
    failed: results.flatMap((result, index) =>
      result.status === "rejected"
        ? // Anything without a reason of its own broke on the way there.
          [{ name: files[index].name, reason: result.reason.reason ?? "unreachable", detail: result.reason.detail }]
        : [],
    ),
  };
}

export function registerAttachmentIpc({ BrowserWindow, clipboard, dialog, ipcMain, isTrusted, files }) {
  const uploadPaths = (paths) => deliver(describePaths(paths), files.upload);
  ipcMain.handle("flecten:pick-attachments", async (event) => {
    if (!isTrusted(event)) return NOTHING;
    const win = BrowserWindow.fromWebContents(event.sender);
    const result = await dialog.showOpenDialog(win, {
      properties: ["openFile", "multiSelections"],
      filters: [
        { name: "All files", extensions: ["*"] },
        { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] },
        { name: "PDF", extensions: ["pdf"] },
        { name: "Audio", extensions: Object.keys(AUDIO_MIME) },
        { name: "Video", extensions: Object.keys(VIDEO_MIME) },
      ],
    });
    if (result.canceled) return NOTHING;
    return uploadPaths(result.filePaths);
  });

  ipcMain.handle("flecten:describe-paths", (event, paths) => {
    if (!isTrusted(event)) return NOTHING;
    return uploadPaths(paths);
  });

  ipcMain.handle("flecten:save-dropped", (event, name, bytes) => {
    if (!isTrusted(event)) return NOTHING;
    const file = saveDroppedFile(name, bytes);
    return file ? deliver([file], files.upload) : { files: [], failed: [{ name, reason: "unreadable" }] };
  });

  ipcMain.handle("flecten:read-image", (event, path) => {
    if (!isTrusted(event)) return null;
    return readImageFile(files.local(path) ?? path);
  });

  ipcMain.handle("flecten:save-edited-image", (event, dataUrl, baseName) => {
    if (!isTrusted(event)) return NOTHING;
    const file = saveEditedImageFile(dataUrl, baseName);
    return file ? deliver([file], files.upload) : NOTHING;
  });

  ipcMain.handle("flecten:paste-image", async (event) => {
    if (!isTrusted(event)) return NOTHING;
    const file = await pasteClipboardImage(clipboard);
    return file ? deliver([file], files.upload) : NOTHING;
  });
}
