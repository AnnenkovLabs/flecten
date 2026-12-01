import {
  type SqliteCell,
  type SqliteInspectResult,
  SqliteInspectSchema,
  type SqliteQueryResult,
  SqliteQueryResultSchema,
  type SqliteTableResult,
  SqliteTableResultSchema,
} from "../../../../shared/file-preview";
import { requestAgent } from "../desktop";
import type { AgentEvent } from "../types";

type Response = Extract<AgentEvent, { type: "response" }>;

export function formatSqliteCell(cell: SqliteCell): string {
  if (cell === null) return "NULL";
  if (typeof cell === "object" && cell.type === "blob") {
    return `BLOB (${cell.bytes} B)`;
  }
  return String(cell);
}

export function fullSqliteCellValue(cell: SqliteCell): string {
  if (cell === null) return "NULL";
  if (typeof cell === "object" && cell.type === "blob") {
    return `BLOB (${cell.bytes} B): ${cell.preview}`;
  }
  return String(cell);
}

/** Reactive read-only SQLite browser state for one IDE tab. */
export class SqliteViewerStore {
  path = "";
  inspect = $state<SqliteInspectResult | null>(null);
  tableData = $state<SqliteTableResult | null>(null);
  queryResult = $state<SqliteQueryResult | null>(null);
  selectedTable = $state<string | null>(null);
  mode = $state<"data" | "schema" | "query">("data");
  search = $state("");
  orderBy = $state<string | null>(null);
  orderDir = $state<"asc" | "desc">("asc");
  offset = $state(0);
  limit = $state(100);
  sql = $state("");
  loading = $state(false);
  loadingTable = $state(false);
  runningQuery = $state(false);
  error = $state<string | null>(null);
  queryError = $state<string | null>(null);
  selectedCell = $state<{ column: string; value: SqliteCell } | null>(null);
  #ticket = 0;

  async load(path: string): Promise<void> {
    this.path = path;
    const ticket = ++this.#ticket;
    this.loading = true;
    this.error = null;
    this.selectedCell = null;
    try {
      const response = await requestAgent<Response>(
        { type: "files.sqlite", action: "inspect", path },
        15_000,
      );
      if (ticket !== this.#ticket) return;
      const result = SqliteInspectSchema.parse(response.sqlite);
      this.inspect = result;
      const tables = result.objects.filter((obj) => obj.type === "table" || obj.type === "view");
      const keep = tables.some((obj) => obj.name === this.selectedTable);
      const nextTable = keep ? this.selectedTable : (tables[0]?.name ?? null);
      this.selectedTable = nextTable;
      if (nextTable) {
        if (!this.sql.trim()) {
          this.sql = `SELECT * FROM "${nextTable.replaceAll('"', '""')}" LIMIT 100;`;
        }
        await this.loadTable(nextTable, 0);
      } else {
        this.tableData = null;
      }
    } catch (error) {
      if (ticket === this.#ticket) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    } finally {
      if (ticket === this.#ticket) this.loading = false;
    }
  }

  async selectTable(table: string): Promise<void> {
    this.selectedTable = table;
    this.mode = "data";
    this.orderBy = null;
    this.orderDir = "asc";
    this.search = "";
    this.offset = 0;
    this.selectedCell = null;
    await this.loadTable(table, 0);
  }

  async toggleSort(column: string): Promise<void> {
    if (!this.selectedTable) return;
    if (this.orderBy === column) {
      if (this.orderDir === "asc") this.orderDir = "desc";
      else this.orderBy = null;
    } else {
      this.orderBy = column;
      this.orderDir = "asc";
    }
    this.offset = 0;
    await this.loadTable(this.selectedTable, 0);
  }

  async applySearch(query: string): Promise<void> {
    this.search = query;
    this.offset = 0;
    if (this.selectedTable) await this.loadTable(this.selectedTable, 0);
  }

  async goToPage(nextOffset: number): Promise<void> {
    if (!this.selectedTable) return;
    this.offset = Math.max(0, nextOffset);
    await this.loadTable(this.selectedTable, this.offset);
  }

  async loadTable(table: string, offset = this.offset): Promise<void> {
    if (!this.path) return;
    const ticket = ++this.#ticket;
    this.loadingTable = true;
    this.error = null;
    try {
      const response = await requestAgent<Response>(
        {
          type: "files.sqlite",
          action: "table",
          path: this.path,
          table,
          limit: this.limit,
          offset,
          ...(this.orderBy ? { orderBy: this.orderBy, orderDir: this.orderDir } : {}),
          ...(this.search.trim() ? { search: this.search.trim() } : {}),
        },
        15_000,
      );
      if (ticket !== this.#ticket) return;
      this.tableData = SqliteTableResultSchema.parse(response.sqlite);
      this.offset = this.tableData.offset;
    } catch (error) {
      if (ticket === this.#ticket) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    } finally {
      if (ticket === this.#ticket) this.loadingTable = false;
    }
  }

  async runQuery(): Promise<void> {
    const query = this.sql.trim();
    if (!this.path || !query) return;
    this.runningQuery = true;
    this.queryError = null;
    this.selectedCell = null;
    try {
      const response = await requestAgent<Response>(
        { type: "files.sqlite", action: "query", path: this.path, sql: query, limit: 200 },
        15_000,
      );
      this.queryResult = SqliteQueryResultSchema.parse(response.sqlite);
    } catch (error) {
      this.queryError = error instanceof Error ? error.message : String(error);
      this.queryResult = null;
    } finally {
      this.runningQuery = false;
    }
  }
}
