import { Database } from "bun:sqlite";
import { copyFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

export type Row = Record<string, unknown>;

/**
 * Reads a database of another browser from a private copy, so nothing is written into its
 * profile and a running browser is not disturbed. `undefined` when the file does not exist.
 */
export async function readDatabase<T>(
  path: string,
  read: (db: Database) => T,
): Promise<T | undefined> {
  const folder = await mkdtemp(join(tmpdir(), "fl-login-"));
  try {
    const copy = join(folder, "db");
    for (const suffix of ["", "-wal", "-shm"]) {
      try {
        await copyFile(path + suffix, copy + suffix);
      } catch (error) {
        const code = (error as NodeJS.ErrnoException).code;
        if (code === "ENOENT") {
          if (suffix) continue;
          return undefined;
        }
        if (code === "EBUSY" || code === "EPERM")
          throw new Error("That browser is holding its files. Close it and try again.");
        throw error;
      }
    }
    const db = new Database(copy, { readonly: true });
    try {
      return read(db);
    } finally {
      db.close();
    }
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
}

/** All rows of a table, after checking it still has the columns this reader needs. */
export function tableRows(db: Database, table: string, required: string[]): Row[] {
  const columns = new Set(
    db
      .query<{ name: string }, []>(`PRAGMA table_info(${table})`)
      .all()
      .map((column) => column.name),
  );
  if (required.some((column) => !columns.has(column)))
    throw new Error("That browser stores its logins in a form Flecten cannot read yet.");
  return db.query<Row, []>(`SELECT * FROM ${table}`).all();
}
