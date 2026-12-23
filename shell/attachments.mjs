import {
  closeSync,
  mkdtempSync,
  openSync,
  readFileSync,
  readSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, extname, join } from "node:path";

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
const AUDIO_MIME = {
  ".mp3": "audio/mpeg",
  ".wav": "audio/wav",
  ".flac": "audio/flac",
  ".ogg": "audio/ogg",
  ".m4a": "audio/mp4",
  ".aac": "audio/aac",
  ".webm": "video/webm",
};
const AUDIO_EXTENSIONS = Object.keys(AUDIO_MIME);
const SNIFF_BYTES = 8192;
const tempDirs = new Set();

export function attachmentMime(name) {
  const extension = extname(name).toLowerCase();
  if (extension === ".pdf") return "application/pdf";
  return IMAGE_MIME[extension] ?? AUDIO_MIME[extension] ?? "application/octet-stream";
}

function makeTempDir() {
  const dir = mkdtempSync(join(tmpdir(), "flecten-images-"));
  tempDirs.add(dir);
  return dir;
}

export function cleanupAttachmentTempDirs() {
  for (const dir of tempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {}
  }
  tempDirs.clear();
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
    if (AUDIO_EXTENSIONS.includes(extension)) return { path, name, size: info.size, kind: "audio" };
    if (extension === ".pdf") return { path, name, size: info.size, kind: "pdf" };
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
        { name: "Audio", extensions: AUDIO_EXTENSIONS.map((extension) => extension.slice(1)) },
      ],
    });
    if (result.canceled) return NOTHING;
    return uploadPaths(result.filePaths);
  });

  ipcMain.handle("flecten:describe-paths", (event, paths) => {
    if (!isTrusted(event)) return NOTHING;
    return uploadPaths(paths);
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
