import { z } from "zod";

export const PREVIEW_KINDS = [
  "text",
  "image",
  "svg",
  "pdf",
  "video",
  "audio",
  "sqlite",
  "csv",
  "binary",
] as const;

export type PreviewKind = (typeof PREVIEW_KINDS)[number];
export const PreviewKindSchema = z.enum(PREVIEW_KINDS);

export interface FileTypeMeta {
  kind: PreviewKind;
  mime: string;
}

const IMAGE_MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  bmp: "image/bmp",
  ico: "image/x-icon",
};

export const VIDEO_MIME: Record<string, string> = {
  mp4: "video/mp4",
  m4v: "video/mp4",
  webm: "video/webm",
  mov: "video/quicktime",
  ogv: "video/ogg",
  mkv: "video/x-matroska",
  avi: "video/x-msvideo",
};

export const AUDIO_MIME: Record<string, string> = {
  mp3: "audio/mpeg",
  wav: "audio/wav",
  ogg: "audio/ogg",
  flac: "audio/flac",
  m4a: "audio/mp4",
  aac: "audio/aac",
  opus: "audio/opus",
  weba: "audio/webm",
};

const SQLITE_EXTENSIONS = new Set(["sqlite", "sqlite3", "db", "db3", "s3db", "sl3"]);

export function fileExtension(path: string): string {
  const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  const name = path.slice(slash + 1).toLowerCase();
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1) : "";
}

/** Resolves a known rich-preview kind and MIME type from a file extension. */
export function fileTypeFromPath(path: string): FileTypeMeta | null {
  const ext = fileExtension(path);
  if (!ext) return null;
  if (IMAGE_MIME[ext]) return { kind: "image", mime: IMAGE_MIME[ext] };
  if (ext === "svg") return { kind: "svg", mime: "image/svg+xml" };
  if (ext === "pdf") return { kind: "pdf", mime: "application/pdf" };
  if (VIDEO_MIME[ext]) return { kind: "video", mime: VIDEO_MIME[ext] };
  if (AUDIO_MIME[ext]) return { kind: "audio", mime: AUDIO_MIME[ext] };
  if (SQLITE_EXTENSIONS.has(ext)) return { kind: "sqlite", mime: "application/x-sqlite3" };
  if (ext === "csv") return { kind: "csv", mime: "text/csv; charset=utf-8" };
  if (ext === "tsv") return { kind: "csv", mime: "text/tab-separated-values; charset=utf-8" };
  return null;
}

/** True when a kind can be served directly via the shell's flecten-media:// stream protocol. */
export function isStreamableMediaKind(kind: PreviewKind): boolean {
  return (
    kind === "image" || kind === "svg" || kind === "pdf" || kind === "video" || kind === "audio"
  );
}

export function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[index]}`;
}

export const SqliteCellSchema = z.union([
  z.null(),
  z.string(),
  z.number(),
  z.boolean(),
  z.object({
    type: z.literal("blob"),
    bytes: z.number().int().nonnegative(),
    preview: z.string(),
  }),
]);
export type SqliteCell = z.infer<typeof SqliteCellSchema>;

export const SqliteObjectSchema = z.object({
  name: z.string(),
  type: z.enum(["table", "view", "index", "trigger"]),
  sql: z.string().nullable(),
  rowCount: z.number().int().nonnegative().optional(),
});
export type SqliteObject = z.infer<typeof SqliteObjectSchema>;

export const SqliteColumnSchema = z.object({
  name: z.string(),
  type: z.string(),
  notnull: z.boolean(),
  pk: z.boolean(),
});
export type SqliteColumn = z.infer<typeof SqliteColumnSchema>;

export const SqliteInspectSchema = z.object({
  action: z.literal("inspect"),
  path: z.string(),
  size: z.number().nonnegative(),
  pageSize: z.number().int().nonnegative(),
  pageCount: z.number().int().nonnegative(),
  encoding: z.string(),
  objects: z.array(SqliteObjectSchema),
});
export type SqliteInspectResult = z.infer<typeof SqliteInspectSchema>;

export const SqliteTableResultSchema = z.object({
  action: z.literal("table"),
  path: z.string(),
  table: z.string(),
  columns: z.array(SqliteColumnSchema),
  rows: z.array(z.array(SqliteCellSchema)),
  totalRows: z.number().int().nonnegative(),
  offset: z.number().int().nonnegative(),
  limit: z.number().int().positive(),
});
export type SqliteTableResult = z.infer<typeof SqliteTableResultSchema>;

export const SqliteQueryResultSchema = z.object({
  action: z.literal("query"),
  path: z.string(),
  columns: z.array(z.string()),
  rows: z.array(z.array(SqliteCellSchema)),
  truncated: z.boolean(),
  durationMs: z.number().nonnegative(),
});
export type SqliteQueryResult = z.infer<typeof SqliteQueryResultSchema>;

export const SqliteResultSchema = z.discriminatedUnion("action", [
  SqliteInspectSchema,
  SqliteTableResultSchema,
  SqliteQueryResultSchema,
]);
export type SqliteResult = z.infer<typeof SqliteResultSchema>;

export type FilesSqliteCommand =
  | { type: "files.sqlite"; requestId: string; action: "inspect"; path: string }
  | {
      type: "files.sqlite";
      requestId: string;
      action: "table";
      path: string;
      table: string;
      limit?: number;
      offset?: number;
      orderBy?: string;
      orderDir?: "asc" | "desc";
      search?: string;
    }
  | {
      type: "files.sqlite";
      requestId: string;
      action: "query";
      path: string;
      sql: string;
      limit?: number;
    };
