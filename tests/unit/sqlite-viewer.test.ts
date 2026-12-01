import { Database } from "bun:sqlite";
import { describe, expect, test } from "bun:test";
import { mkdtemp, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inspectSqliteFile } from "../../src/app/sqlite-viewer";

async function withTempDb(fn: (cwd: string, dbPath: string) => Promise<void>): Promise<void> {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-sqlite-"));
  const dbPath = join(cwd, "sample.sqlite");
  const db = new Database(dbPath);
  db.exec(`
    CREATE TABLE users (
      id INTEGER PRIMARY KEY,
      name TEXT NOT NULL,
      email TEXT,
      avatar BLOB
    );
    CREATE VIEW active_users AS SELECT id, name FROM users WHERE email IS NOT NULL;
    CREATE INDEX idx_users_name ON users(name);
  `);
  const insert = db.query("INSERT INTO users (name, email, avatar) VALUES (?, ?, ?)");
  insert.run("Alice", "alice@example.com", new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
  insert.run("Bob", null, null);
  insert.run("Charlie", "charlie@example.com", null);
  db.close();
  try {
    await fn(cwd, dbPath);
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}

describe("inspectSqliteFile", () => {
  test("inspects tables, views, indexes, and row counts", async () => {
    await withTempDb(async (cwd) => {
      const result = await inspectSqliteFile(cwd, { action: "inspect", path: "sample.sqlite" });
      expect(result.action).toBe("inspect");
      if (result.action !== "inspect") return;
      expect(result.path).toBe("sample.sqlite");
      expect(result.pageSize).toBeGreaterThan(0);
      expect(result.objects.map((obj) => `${obj.type}:${obj.name}`)).toEqual([
        "table:users",
        "view:active_users",
        "index:idx_users_name",
      ]);
      expect(result.objects[0]?.rowCount).toBe(3);
      expect(result.objects[1]?.rowCount).toBe(2);
    });
  });

  test("reads paginated, sorted, and filtered table rows with blob and null cells", async () => {
    await withTempDb(async (cwd) => {
      const sorted = await inspectSqliteFile(cwd, {
        action: "table",
        path: "sample.sqlite",
        table: "users",
        limit: 2,
        offset: 0,
        orderBy: "name",
        orderDir: "desc",
      });
      expect(sorted.action).toBe("table");
      if (sorted.action !== "table") return;
      expect(sorted.totalRows).toBe(3);
      expect(sorted.rows.length).toBe(2);
      expect(sorted.rows[0]?.[1]).toBe("Charlie");
      expect(sorted.rows[1]?.[1]).toBe("Bob");
      expect(sorted.rows[1]?.[2]).toBeNull();

      const filtered = await inspectSqliteFile(cwd, {
        action: "table",
        path: "sample.sqlite",
        table: "users",
        search: "alice",
      });
      if (filtered.action !== "table") return;
      expect(filtered.totalRows).toBe(1);
      expect(filtered.rows[0]?.[1]).toBe("Alice");
      expect(filtered.rows[0]?.[3]).toEqual({
        type: "blob",
        bytes: 4,
        preview: "89 50 4e 47",
      });
    });
  });

  test("runs read-only SQL queries and rejects write statements", async () => {
    await withTempDb(async (cwd) => {
      const query = await inspectSqliteFile(cwd, {
        action: "query",
        path: "sample.sqlite",
        sql: "SELECT name FROM users WHERE id = 1",
      });
      expect(query.action).toBe("query");
      if (query.action !== "query") return;
      expect(query.columns).toEqual(["name"]);
      expect(query.rows).toEqual([["Alice"]]);
      expect(query.truncated).toBe(false);

      await expect(
        inspectSqliteFile(cwd, {
          action: "query",
          path: "sample.sqlite",
          sql: "DELETE FROM users",
        }),
      ).rejects.toThrow();
    });
  });

  test("rejects paths escaping the workspace", async () => {
    await withTempDb(async (cwd) => {
      const outside = await mkdtemp(join(tmpdir(), "flecten-sqlite-outside-"));
      try {
        const outsideDb = join(outside, "ext.sqlite");
        const db = new Database(outsideDb);
        db.exec("CREATE TABLE t (id INTEGER)");
        db.close();
        await symlink(outsideDb, join(cwd, "escape.sqlite"));

        await expect(
          inspectSqliteFile(cwd, { action: "inspect", path: "../ext.sqlite" }),
        ).rejects.toThrow();
        await expect(
          inspectSqliteFile(cwd, { action: "inspect", path: "escape.sqlite" }),
        ).rejects.toThrow("outside");
      } finally {
        await rm(outside, { recursive: true, force: true });
      }
    });
  });

  test("streams limited queries without materializing all rows and keeps duplicate columns", async () => {
    await withTempDb(async (cwd) => {
      const recursive = await inspectSqliteFile(cwd, {
        action: "query",
        path: "sample.sqlite",
        sql: "WITH RECURSIVE cnt(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM cnt WHERE n < 10000) SELECT n FROM cnt",
        limit: 5,
      });
      expect(recursive.action).toBe("query");
      if (recursive.action !== "query") return;
      expect(recursive.rows).toEqual([[1], [2], [3], [4], [5]]);
      expect(recursive.truncated).toBe(true);

      const dupCols = await inspectSqliteFile(cwd, {
        action: "query",
        path: "sample.sqlite",
        sql: "SELECT 1 AS a, 2 AS a",
      });
      expect(dupCols.action).toBe("query");
      if (dupCols.action !== "query") return;
      expect(dupCols.columns).toEqual(["a", "a"]);
      expect(dupCols.rows).toEqual([[1, 2]]);
    });
  });
});
