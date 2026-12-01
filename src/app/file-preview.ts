import { createHash } from "node:crypto";
import { realpath, stat } from "node:fs/promises";
import { resolve } from "node:path";
import { type FileTypeMeta, fileTypeFromPath, type PreviewKind } from "../../shared/file-preview";
import { detectEncoding, SAMPLE_BYTES, sampleFile } from "../tools/util/encoding";
import { displayPath, isInside } from "../tools/util/paths";
import { redact } from "../util/redact";

/** Bytes the viewer gets at most; the rest stays on disk and the reply says so.
 * ponytail: no paging past the first 512 KB; a huge log opens in an external editor. */
export const PREVIEW_BYTES = 512 * 1024;

const SQLITE_MAGIC = new TextEncoder().encode("SQLite format 3\0");
const PDF_MAGIC = new TextEncoder().encode("%PDF-");

function startsWithBytes(data: Uint8Array, prefix: Uint8Array): boolean {
  if (data.length < prefix.length) return false;
  for (let index = 0; index < prefix.length; index += 1) {
    if (data[index] !== prefix[index]) return false;
  }
  return true;
}

function detectBinaryMeta(path: string, sample: Uint8Array): FileTypeMeta {
  if (startsWithBytes(sample, SQLITE_MAGIC)) {
    return { kind: "sqlite", mime: "application/x-sqlite3" };
  }
  if (startsWithBytes(sample, PDF_MAGIC)) {
    return { kind: "pdf", mime: "application/pdf" };
  }
  const byPath = fileTypeFromPath(path);
  if (byPath && byPath.kind !== "text" && byPath.kind !== "csv" && byPath.kind !== "svg") {
    return byPath;
  }
  if (
    sample.length >= 8 &&
    sample[0] === 0x89 &&
    sample[1] === 0x50 &&
    sample[2] === 0x4e &&
    sample[3] === 0x47
  ) {
    return { kind: "image", mime: "image/png" };
  }
  if (sample.length >= 3 && sample[0] === 0xff && sample[1] === 0xd8 && sample[2] === 0xff) {
    return { kind: "image", mime: "image/jpeg" };
  }
  if (
    sample.length >= 6 &&
    sample[0] === 0x47 &&
    sample[1] === 0x49 &&
    sample[2] === 0x46 &&
    sample[3] === 0x38
  ) {
    return { kind: "image", mime: "image/gif" };
  }
  if (
    sample.length >= 12 &&
    sample[0] === 0x52 &&
    sample[1] === 0x49 &&
    sample[2] === 0x46 &&
    sample[3] === 0x46 &&
    sample[8] === 0x57 &&
    sample[9] === 0x45 &&
    sample[10] === 0x42 &&
    sample[11] === 0x50
  ) {
    return { kind: "image", mime: "image/webp" };
  }
  return { kind: "binary", mime: "application/octet-stream" };
}

/** One file as the window may show it: from inside the project, bounded and redacted. */
export interface FilePreview {
  /** Path relative to the project, with forward slashes. */
  path: string;
  size: number;
  text: string;
  truncated: boolean;
  binary: boolean;
  /** Semantic viewer kind for rich IDE previews (image, pdf, video, audio, sqlite, svg, csv). */
  kind?: PreviewKind;
  mime?: string;
  /** Present only when the full UTF-8 source can be saved without information loss. */
  hash?: string;
  readOnlyReason?: string;
}

export function fileHash(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

/**
 * Reads a project file or a tool log for the built-in viewer. Symlinks resolve before the
 * check, so a link cannot lead outside the project; FIFOs and devices are refused.
 */
export async function previewFile(cwd: string, path: string): Promise<FilePreview> {
  const root = await realpath(cwd);
  let target: string;
  try {
    target = await realpath(resolve(root, path));
  } catch {
    throw new Error(`file not found: ${path}`);
  }
  if (!isInside(root, target)) throw new Error(`file is outside the project: ${path}`);
  const info = await stat(target);
  if (!info.isFile()) throw new Error(`not a regular file: ${path}`);
  const shown = displayPath(root, target);
  const normalizedShown = process.platform === "win32" ? shown.toLowerCase() : shown;
  if (
    normalizedShown === ".flecten-migration" ||
    normalizedShown.startsWith(".flecten-migration/") ||
    normalizedShown === "secrets.json" ||
    normalizedShown.endsWith("/secrets.json")
  ) {
    throw new Error(`protected file cannot be previewed: ${path}`);
  }
  const bytes = await sampleFile(target, info.size, PREVIEW_BYTES);
  const detected = detectEncoding(bytes.subarray(0, SAMPLE_BYTES));
  const binaryMeta = detectBinaryMeta(shown, bytes.subarray(0, 64));
  if (detected.binary || binaryMeta.kind === "sqlite" || binaryMeta.kind === "pdf") {
    return {
      path: shown,
      size: info.size,
      text: "",
      truncated: false,
      binary: true,
      kind: binaryMeta.kind,
      mime: binaryMeta.mime,
      readOnlyReason: "Binary file (read-only).",
    };
  }
  const textMeta = fileTypeFromPath(shown);
  const textKind: PreviewKind =
    textMeta && (textMeta.kind === "svg" || textMeta.kind === "csv") ? textMeta.kind : "text";
  const truncated = info.size > bytes.length;
  let text = new TextDecoder(detected.encoding).decode(bytes.subarray(detected.bomBytes));
  if (truncated) {
    // A cut in the middle of a line would show half a line as if it were the last one.
    const lastBreak = text.lastIndexOf("\n");
    if (lastBreak > 0) text = text.slice(0, lastBreak + 1);
  }
  const safeText = redact(text);
  const internal = shown.split("/")[0];
  let readOnlyReason: string | undefined;
  if (truncated) readOnlyReason = "File exceeds 512 KB. Open it in an external editor.";
  else if (detected.encoding !== "utf-8") readOnlyReason = "Editing requires UTF-8 text.";
  else if (safeText !== text)
    readOnlyReason = "Secrets redacted (read-only). Edit in an external editor.";
  else if ([".git", ".flecten", ".liquid", ".flecten-migration"].includes(internal ?? ""))
    readOnlyReason = "Internal file (read-only).";
  else {
    try {
      new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
      readOnlyReason = "Invalid UTF-8 (read-only). Open in an external editor.";
    }
  }
  return {
    path: shown,
    size: info.size,
    text: safeText,
    truncated,
    binary: false,
    kind: textKind,
    ...(textMeta && textKind !== "text" ? { mime: textMeta.mime } : {}),
    ...(readOnlyReason ? { readOnlyReason } : { hash: fileHash(bytes) }),
  };
}
