import type { Stats } from "node:fs";
import { stat } from "node:fs/promises";
import { extname } from "node:path";
import { hasAvailableLanguageServer } from "./availability";
import { runFastNativeCheck } from "./checkers";
import { LspClient, resolveLspSpec } from "./lsp";
import { TsServerClient } from "./tsserver";
import {
  computeDiagnosticDelta,
  type DiagnosticItem,
  type DiagnosticSnapshot,
  type FileDiagnostics,
} from "./types";

const MAX_FILE_BYTES = 512 * 1024;
const MAX_CACHE_ENTRIES = 128;

const SUPPORTED_EXTENSIONS = new Set([
  ".ts",
  ".tsx",
  ".mts",
  ".cts",
  ".js",
  ".jsx",
  ".mjs",
  ".cjs",
  ".py",
  ".json",
  ".go",
  ".rs",
  ".sh",
  ".bash",
  ".c",
  ".h",
  ".cpp",
  ".cc",
  ".cxx",
  ".hpp",
  ".hh",
  ".hxx",
  ".svelte",
  ".zig",
  ".rb",
  ".php",
]);

const TS_EXTENSIONS = new Set([".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]);

interface CacheEntry {
  readonly hash: string;
  readonly items: readonly DiagnosticItem[];
}

export interface DiagnosticsServiceOptions {
  enableServers?: boolean;
}

/**
 * Computes strictly new file diagnostics introduced by an edit, write, or patch.
 * Prefers warm persistent language servers (tsserver / LSP) and falls back to instant native checks.
 */
export class DiagnosticsService implements FileDiagnostics {
  readonly #tsserver: TsServerClient | undefined;
  readonly #lsps = new Map<string, LspClient>();
  readonly #cache = new Map<string, CacheEntry>();
  readonly #enableServers: boolean;
  #hasServer: boolean | undefined;

  constructor(
    private readonly cwd: string,
    options: DiagnosticsServiceOptions = {},
  ) {
    this.#enableServers = options.enableServers !== false;
    this.#tsserver = this.#enableServers ? new TsServerClient(cwd) : undefined;
  }

  hasLanguageServer(): boolean {
    this.#hasServer ??= hasAvailableLanguageServer(this.cwd, this.#enableServers);
    return this.#hasServer;
  }

  async beforeWrite(paths: readonly string[], signal?: AbortSignal): Promise<DiagnosticSnapshot> {
    const snapshot = new Map<string, readonly DiagnosticItem[]>();
    if (signal?.aborted) return snapshot;
    for (const file of paths) {
      if (signal?.aborted) break;
      if (!this.#isSupported(file)) continue;
      const items = await this.#inspect(file, signal).catch(() => undefined);
      if (items) snapshot.set(file, items);
    }
    return snapshot;
  }

  async afterWrite(
    paths: readonly string[],
    before: DiagnosticSnapshot,
    signal?: AbortSignal,
  ): Promise<DiagnosticItem[]> {
    if (signal?.aborted) return [];
    const delta: DiagnosticItem[] = [];
    for (const file of paths) {
      if (signal?.aborted) break;
      if (!this.#isSupported(file)) continue;
      const after = await this.#inspect(file, signal).catch(() => undefined);
      if (!after || after.length === 0) continue;
      const previous = before.get(file) ?? [];
      delta.push(...computeDiagnosticDelta(previous, after));
    }
    return delta;
  }

  async inspectFile(
    file: string,
    options?: { includeWarnings?: boolean },
    signal?: AbortSignal,
  ): Promise<readonly DiagnosticItem[] | undefined> {
    if (!options?.includeWarnings) return this.#inspect(file, signal);
    let info: Stats;
    try {
      info = await stat(file);
    } catch {
      return undefined;
    }
    if (!info.isFile() || info.size > MAX_FILE_BYTES) return undefined;
    const content = await Bun.file(file).text();
    if (this.#enableServers) {
      const lsp = this.#lspFor(file);
      if (lsp?.usable) {
        const items = await lsp.check(file, content, signal, true);
        if (items !== undefined) return items;
      }
    }
    return this.#inspect(file, signal);
  }

  async queryLsp(
    file: string,
    method: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<unknown> {
    if (!this.#enableServers || signal?.aborted) return undefined;
    let content = "";
    try {
      const info = await stat(file);
      if (info.isFile() && info.size <= MAX_FILE_BYTES) {
        content = await Bun.file(file).text();
      }
    } catch {
      return undefined;
    }
    const lsp = this.#lspFor(file);
    if (lsp?.usable) {
      const res = await lsp.query(file, content, method, params, signal);
      if (res !== undefined) return res;
    }
    const ext = extname(file).toLowerCase();
    if (TS_EXTENSIONS.has(ext) && this.#tsserver?.isAvailable()) {
      return this.#tsserver.queryLsp(file, content, method, params, signal);
    }
    return undefined;
  }

  async dispose(): Promise<void> {
    await this.#tsserver?.dispose();
    await Promise.all([...this.#lsps.values()].map((client) => client.dispose()));
    this.#lsps.clear();
    this.#cache.clear();
  }

  #isSupported(file: string): boolean {
    return SUPPORTED_EXTENSIONS.has(extname(file).toLowerCase());
  }

  async #inspect(
    file: string,
    signal?: AbortSignal,
  ): Promise<readonly DiagnosticItem[] | undefined> {
    let info: Stats;
    try {
      info = await stat(file);
    } catch {
      return undefined;
    }
    if (!info.isFile() || info.size > MAX_FILE_BYTES) return undefined;
    const content = await Bun.file(file).text();
    const hash = String(Bun.hash(content));
    const cached = this.#cache.get(file);
    if (cached && cached.hash === hash) return cached.items;

    const ext = extname(file).toLowerCase();
    let items: DiagnosticItem[] | undefined;

    if (this.#enableServers && TS_EXTENSIONS.has(ext) && this.#tsserver?.isAvailable()) {
      items = await this.#tsserver.check(file, content, signal);
    }
    if (items === undefined && this.#enableServers) {
      const lsp = this.#lspFor(file);
      if (lsp?.usable) {
        items = await lsp.check(file, content, signal);
      }
    }
    if (items === undefined) {
      items = await runFastNativeCheck(file, content, this.cwd, signal);
    }

    if (this.#cache.size >= MAX_CACHE_ENTRIES) {
      const oldest = this.#cache.keys().next().value;
      if (oldest !== undefined) this.#cache.delete(oldest);
    }
    this.#cache.set(file, { hash, items });
    return items;
  }

  #lspFor(file: string): LspClient | undefined {
    const spec = resolveLspSpec(this.cwd, file);
    if (!spec) return undefined;
    let client = this.#lsps.get(spec.id);
    if (!client) {
      client = new LspClient(this.cwd, spec);
      this.#lsps.set(spec.id, client);
    }
    return client;
  }
}
