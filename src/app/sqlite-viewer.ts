import { Database } from "bun:sqlite";
import { realpath, stat } from "node:fs/promises";
import { resolve } from "node:path";
import { z } from "zod";
import type {
  SqliteCell,
  SqliteColumn,
  SqliteInspectResult,
  SqliteObject,
  SqliteQueryResult,
  SqliteResult,
  SqliteTableResult,
} from "../../shared/file-preview";
import { displayPath, isInside } from "../tools/util/paths";

const MAX_OBJECTS = 500;
const MAX_ROWS = 500;
const MAX_CELL_CHARS = 4096;
const MAX_BLOB_PREVIEW_BYTES = 24;

const PathSchema = z
  .string()
  .min(1)
  .max(4096)
  .refine((value) => !value.includes("\0"));

const SqliteCommandSchema = z.discriminatedUnion("action", [
  z.object({
    action: z.literal("inspect"),
    path: PathSchema,
  }),
  z.object({
    action: z.literal("table"),
    path: PathSchema,
    table: z.string().min(1).max(256),
    limit: z.number().int().min(1).max(MAX_ROWS).default(100),
    offset: z.number().int().min(0).default(0),
    orderBy: z.string().min(1).max(256).optional(),
    orderDir: z.enum(["asc", "desc"]).optional(),
    search: z.string().max(256).optional(),
  }),
  z.object({
    action: z.literal("query"),
    path: PathSchema,
    sql: z.string().min(1).max(20_000),
    limit: z.number().int().min(1).max(MAX_ROWS).default(200),
  }),
]);

function quoteIdentifier(name: string): string {
  return `"${name.replaceAll('"', '""')}"`;
}

function serializeCell(value: unknown): SqliteCell {
  if (value === null || value === undefined) return null;
  if (typeof value === "number" || typeof value === "boolean") return value;
  if (typeof value === "bigint") return value.toString();
  if (value instanceof Uint8Array || ArrayBuffer.isView(value)) {
    const bytes =
      value instanceof Uint8Array
        ? value
        : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
    const slice = bytes.subarray(0, MAX_BLOB_PREVIEW_BYTES);
    const hex = Array.from(slice, (byte) => byte.toString(16).padStart(2, "0")).join(" ");
    const suffix = bytes.byteLength > MAX_BLOB_PREVIEW_BYTES ? " ..." : "";
    return { type: "blob", bytes: bytes.byteLength, preview: `${hex}${suffix}` };
  }
  const text = String(value);
  return text.length > MAX_CELL_CHARS ? `${text.slice(0, MAX_CELL_CHARS)}...` : text;
}

async function resolveDatabasePath(
  cwd: string,
  path: string,
): Promise<{ target: string; shown: string; size: number }> {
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
  return { target, shown: displayPath(root, target), size: info.size };
}

function readPragmaNumber(db: Database, pragma: string): number {
  const row = db.query(`PRAGMA ${pragma}`).get() as Record<string, unknown> | null;
  const first = row ? Object.values(row)[0] : 0;
  return typeof first === "number" && Number.isFinite(first) ? Math.max(0, Math.trunc(first)) : 0;
}

function readPragmaString(db: Database, pragma: string): string {
  const row = db.query(`PRAGMA ${pragma}`).get() as Record<string, unknown> | null;
  const first = row ? Object.values(row)[0] : "";
  return typeof first === "string" ? first : "";
}

function inspectDatabase(db: Database, path: string, size: number): SqliteInspectResult {
  const rawObjects = db
    .query(
      `SELECT name, type, sql FROM sqlite_master
       WHERE type IN ('table', 'view', 'index', 'trigger')
       AND name NOT LIKE 'sqlite_%'
       ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 WHEN 'index' THEN 2 ELSE 3 END, name ASC
       LIMIT ?`,
    )
    .all(MAX_OBJECTS) as Array<{ name: string; type: string; sql: string | null }>;

  const objects: SqliteObject[] = rawObjects.map((entry) => {
    const type =
      entry.type === "view" || entry.type === "index" || entry.type === "trigger"
        ? entry.type
        : "table";
    let rowCount: number | undefined;
    if (type === "table" || type === "view") {
      try {
        const countRow = db
          .query(`SELECT COUNT(*) AS total FROM ${quoteIdentifier(entry.name)}`)
          .get() as { total?: unknown } | null;
        if (typeof countRow?.total === "number") rowCount = countRow.total;
        else if (typeof countRow?.total === "bigint") rowCount = Number(countRow.total);
      } catch {
        // Broken view or virtual table: still list the object without a row count.
      }
    }
    return {
      name: entry.name,
      type,
      sql: entry.sql ?? null,
      ...(rowCount === undefined ? {} : { rowCount }),
    };
  });

  return {
    action: "inspect",
    path,
    size,
    pageSize: readPragmaNumber(db, "page_size"),
    pageCount: readPragmaNumber(db, "page_count"),
    encoding: readPragmaString(db, "encoding") || "UTF-8",
    objects,
  };
}

function readTable(
  db: Database,
  path: string,
  options: {
    table: string;
    limit: number;
    offset: number;
    orderBy?: string | undefined;
    orderDir?: "asc" | "desc" | undefined;
    search?: string | undefined;
  },
): SqliteTableResult {
  const exists = db
    .query(`SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name = ? LIMIT 1`)
    .get(options.table) as { name: string } | null;
  if (!exists) throw new Error(`table or view not found: ${options.table}`);

  const quotedTable = quoteIdentifier(exists.name);
  const rawCols = db.query(`PRAGMA table_info(${quotedTable})`).all() as Array<{
    name: string;
    type: string;
    notnull: number;
    pk: number;
  }>;
  const columns: SqliteColumn[] = rawCols.map((col) => ({
    name: col.name,
    type: col.type || "",
    notnull: Boolean(col.notnull),
    pk: Boolean(col.pk),
  }));

  const search = options.search?.trim() ?? "";
  let whereClause = "";
  const params: Array<string | number> = [];
  if (search.length > 0 && columns.length > 0) {
    const escaped = search.replaceAll("\\", "\\\\").replaceAll("%", "\\%").replaceAll("_", "\\_");
    const likePattern = `%${escaped}%`;
    const predicates = columns.map(
      (col) => `CAST(${quoteIdentifier(col.name)} AS TEXT) LIKE ? ESCAPE '\\'`,
    );
    whereClause = ` WHERE ${predicates.join(" OR ")}`;
    for (let index = 0; index < columns.length; index += 1) params.push(likePattern);
  }

  let orderClause = "";
  if (options.orderBy) {
    const matched = columns.find((col) => col.name === options.orderBy);
    if (!matched) throw new Error(`unknown column: ${options.orderBy}`);
    const direction = options.orderDir === "desc" ? "DESC" : "ASC";
    orderClause = ` ORDER BY ${quoteIdentifier(matched.name)} ${direction}`;
  }

  const countRow = db
    .query(`SELECT COUNT(*) AS total FROM ${quotedTable}${whereClause}`)
    .get(...params) as { total?: unknown } | null;
  const totalRows =
    typeof countRow?.total === "number"
      ? countRow.total
      : typeof countRow?.total === "bigint"
        ? Number(countRow.total)
        : 0;

  const stmt = db.query(
    `SELECT * FROM ${quotedTable}${whereClause}${orderClause} LIMIT ? OFFSET ?`,
  );
  const rawRows = stmt.values(...params, options.limit, options.offset);
  const rows = rawRows.map((row) => row.map(serializeCell));

  return {
    action: "table",
    path,
    table: exists.name,
    columns,
    rows,
    totalRows,
    offset: options.offset,
    limit: options.limit,
  };
}

function runReadOnlyQuery(
  db: Database,
  path: string,
  sql: string,
  limit: number,
): SqliteQueryResult {
  const trimmed = sql.trim();
  if (!trimmed) throw new Error("SQL query cannot be empty.");
  const started = performance.now();
  const stmt = db.query(trimmed);
  const columns = stmt.columnNames;
  const rows: SqliteCell[][] = [];
  let truncated = false;
  if (new Set(columns).size === columns.length) {
    for (const record of stmt.iterate() as IterableIterator<Record<string, unknown>>) {
      if (rows.length >= limit) {
        truncated = true;
        break;
      }
      rows.push(columns.map((col) => serializeCell(record[col])));
    }
  } else {
    const rawRows = stmt.values();
    truncated = rawRows.length > limit;
    for (const row of rawRows.slice(0, limit)) rows.push(row.map(serializeCell));
  }
  const durationMs = Math.max(0, Math.round((performance.now() - started) * 10) / 10);
  return {
    action: "query",
    path,
    columns,
    rows,
    truncated,
    durationMs,
  };
}

/** Opens a workspace SQLite database strictly read-only for IDE inspection and queries. */
export async function inspectSqliteFile(cwd: string, input: unknown): Promise<SqliteResult> {
  const command = SqliteCommandSchema.parse(input);
  const { target, shown, size } = await resolveDatabasePath(cwd, command.path);
  let db: Database;
  try {
    db = new Database(target, { readonly: true });
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`Could not open SQLite database: ${message}`);
  }
  try {
    db.exec("PRAGMA busy_timeout = 1000;");
    if (command.action === "inspect") return inspectDatabase(db, shown, size);
    if (command.action === "table") return readTable(db, shown, command);
    return runReadOnlyQuery(db, shown, command.sql, command.limit);
  } finally {
    db.close();
  }
}
