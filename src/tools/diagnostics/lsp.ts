import { existsSync } from "node:fs";
import { extname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { settleChildPipe } from "../../util/child-pipe";
import { endProcess } from "../../util/end-process";
import type { DiagnosticItem } from "./types";

const COLD_TIMEOUT_MS = 15_000;
const WARM_TIMEOUT_MS = 3_000;
const MAX_FAILURES = 3;
const COOLDOWN_MS = 60_000;

export interface LspServerSpec {
  readonly id: string;
  readonly languageId: string;
  readonly cmd: readonly string[];
}

interface RawLspDiagnostic {
  range?: { start?: { line?: number; character?: number } };
  severity?: number;
  code?: string | number;
  source?: string;
  message?: string;
}

interface Waiter {
  resolve(items: DiagnosticItem[] | undefined): void;
  timer: ReturnType<typeof setTimeout>;
}

export function resolveLspSpec(cwd: string, file: string): LspServerSpec | undefined {
  const ext = extname(file).toLowerCase();
  if ([".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"].includes(ext)) {
    const tsls = Bun.which("typescript-language-server");
    if (tsls) {
      const lang =
        ext.startsWith(".ts") || ext === ".mts" || ext === ".cts" ? "typescript" : "javascript";
      return { id: "typescript", languageId: lang, cmd: [tsls, "--stdio"] };
    }
    return undefined;
  }
  if (ext === ".py") {
    const based = Bun.which("basedpyright-langserver");
    if (based) return { id: "python", languageId: "python", cmd: [based, "--stdio"] };
    const pyright = Bun.which("pyright-langserver");
    if (pyright) return { id: "python", languageId: "python", cmd: [pyright, "--stdio"] };
    return undefined;
  }
  if (ext === ".go" && existsSync(join(cwd, "go.mod"))) {
    const gopls = Bun.which("gopls");
    if (gopls) return { id: "go", languageId: "go", cmd: [gopls] };
    return undefined;
  }
  if (ext === ".rs" && existsSync(join(cwd, "Cargo.toml"))) {
    const ra = Bun.which("rust-analyzer");
    if (ra) return { id: "rust", languageId: "rust", cmd: [ra] };
    return undefined;
  }
  if ([".c", ".h", ".cpp", ".cc", ".cxx", ".hpp", ".hh", ".hxx"].includes(ext)) {
    const clangd = Bun.which("clangd");
    if (clangd) return { id: "clangd", languageId: ext === ".c" ? "c" : "cpp", cmd: [clangd] };
    return undefined;
  }
  if (ext === ".svelte") {
    const svelte = Bun.which("svelteserver");
    if (svelte) return { id: "svelte", languageId: "svelte", cmd: [svelte, "--stdio"] };
    return undefined;
  }
  if (ext === ".zig") {
    const zls = Bun.which("zls");
    if (zls) return { id: "zig", languageId: "zig", cmd: [zls] };
    return undefined;
  }
  if (ext === ".rb") {
    const solargraph = Bun.which("solargraph");
    if (solargraph) return { id: "ruby", languageId: "ruby", cmd: [solargraph, "stdio"] };
    return undefined;
  }
  if (ext === ".php") {
    const php = Bun.which("intelephense");
    if (php) return { id: "php", languageId: "php", cmd: [php, "--stdio"] };
    return undefined;
  }
  return undefined;
}

function parseContentLength(header: string): number | undefined {
  for (const line of header.split("\r\n")) {
    const colon = line.indexOf(":");
    if (colon < 0) continue;
    if (line.slice(0, colon).trim().toLowerCase() !== "content-length") continue;
    const parsed = Number.parseInt(line.slice(colon + 1).trim(), 10);
    if (Number.isFinite(parsed) && parsed >= 0) return parsed;
  }
  return undefined;
}

/** Persistent stdio JSON-RPC 2.0 client collecting publishDiagnostics errors for edited files. */
export class LspClient {
  #proc: ReturnType<typeof Bun.spawn> | undefined;
  #id = 0;
  #initialized = false;
  #disposed = false;
  #failures = 0;
  #cooldownUntil = 0;
  #buffer = Buffer.alloc(0);
  #versions = new Map<string, number>();
  #responses = new Map<
    number,
    {
      resolve(value: unknown): void;
      reject(err: Error): void;
      timer: ReturnType<typeof setTimeout>;
    }
  >();
  #waiters = new Map<string, Waiter>();
  #queue: Promise<void> = Promise.resolve();

  constructor(
    private readonly cwd: string,
    private readonly spec: LspServerSpec,
  ) {}

  get usable(): boolean {
    if (this.#disposed) return false;
    if (this.#failures >= MAX_FAILURES && Date.now() < this.#cooldownUntil) return false;
    if (this.#failures >= MAX_FAILURES && Date.now() >= this.#cooldownUntil) {
      this.#failures = 0;
      this.#cooldownUntil = 0;
    }
    return true;
  }

  async check(
    file: string,
    content: string,
    signal?: AbortSignal,
    includeWarnings = false,
  ): Promise<DiagnosticItem[] | undefined> {
    if (!this.usable || signal?.aborted) return undefined;
    let output: DiagnosticItem[] | undefined;
    const task = this.#queue.then(async () => {
      output = await this.#checkSerialized(file, content, signal, includeWarnings);
    });
    this.#queue = task.catch(() => undefined);
    await task;
    return output;
  }

  async query(
    file: string,
    content: string,
    method: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<unknown> {
    if (!this.usable || signal?.aborted) return undefined;
    let output: unknown;
    const task = this.#queue.then(async () => {
      output = await this.#querySerialized(file, content, method, params, signal);
    });
    this.#queue = task.catch(() => undefined);
    await task;
    return output;
  }

  async #syncDocument(file: string, content: string, signal?: AbortSignal): Promise<string> {
    if (!this.#initialized) await this.#startAndInitialize(signal);
    const uri = pathToFileURL(file).href;
    const version = (this.#versions.get(uri) ?? 0) + 1;
    if (version === 1) {
      this.#notify("textDocument/didOpen", {
        textDocument: { uri, languageId: this.spec.languageId, version, text: content },
      });
    } else {
      this.#notify("textDocument/didChange", {
        textDocument: { uri, version },
        contentChanges: [{ text: content }],
      });
    }
    this.#versions.set(uri, version);
    return uri;
  }

  async #querySerialized(
    file: string,
    content: string,
    method: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<unknown> {
    if (!this.usable || signal?.aborted) return undefined;
    try {
      const wasInit = this.#initialized;
      const uri = await this.#syncDocument(file, content, signal);
      const timeout = wasInit ? WARM_TIMEOUT_MS : COLD_TIMEOUT_MS;
      const enriched =
        method === "workspace/symbol" ? params : { textDocument: { uri }, ...params };
      const result = await this.#request(method, enriched, timeout, signal);
      this.#failures = 0;
      this.#cooldownUntil = 0;
      return result;
    } catch {
      this.#recordFailure();
      await this.#reset();
      return undefined;
    }
  }

  async #checkSerialized(
    file: string,
    content: string,
    signal?: AbortSignal,
    includeWarnings = false,
  ): Promise<DiagnosticItem[] | undefined> {
    if (!this.usable || signal?.aborted) return undefined;
    try {
      if (!this.#initialized) {
        await this.#startAndInitialize(signal);
      }
      const uri = pathToFileURL(file).href;
      const version = (this.#versions.get(uri) ?? 0) + 1;
      const timeout = version === 1 ? COLD_TIMEOUT_MS : WARM_TIMEOUT_MS;
      const wait = this.#awaitDiagnostics(uri, timeout, signal);
      if (version === 1) {
        this.#notify("textDocument/didOpen", {
          textDocument: { uri, languageId: this.spec.languageId, version, text: content },
        });
      } else {
        this.#notify("textDocument/didChange", {
          textDocument: { uri, version },
          contentChanges: [{ text: content }],
        });
      }
      this.#versions.set(uri, version);
      const items = await wait;
      this.#failures = 0;
      this.#cooldownUntil = 0;
      return includeWarnings ? items : items?.filter((item) => item.severity !== "warning");
    } catch {
      this.#recordFailure();
      await this.#reset();
      return undefined;
    }
  }

  #recordFailure(): void {
    this.#failures += 1;
    if (this.#failures >= MAX_FAILURES) {
      this.#cooldownUntil = Date.now() + COOLDOWN_MS;
    }
  }

  async #startAndInitialize(signal?: AbortSignal): Promise<void> {
    this.#proc = Bun.spawn({
      cmd: [...this.spec.cmd],
      cwd: this.cwd,
      stdin: "pipe",
      stdout: "pipe",
      stderr: "ignore",
    });
    this.#buffer = Buffer.alloc(0);
    this.#versions.clear();
    void this.#readLoop(this.#proc);
    const rootUri = pathToFileURL(this.cwd).href;
    await this.#request(
      "initialize",
      {
        processId: process.pid,
        rootUri,
        capabilities: {
          textDocument: { publishDiagnostics: {} },
        },
      },
      COLD_TIMEOUT_MS,
      signal,
    );
    this.#notify("initialized", {});
    this.#initialized = true;
  }

  #awaitDiagnostics(
    uri: string,
    timeoutMs: number,
    signal?: AbortSignal,
  ): Promise<DiagnosticItem[] | undefined> {
    return new Promise((resolve) => {
      const prev = this.#waiters.get(uri);
      if (prev) clearTimeout(prev.timer);
      const cleanup = () => signal?.removeEventListener("abort", onAbort);
      const onAbort = () => {
        this.#waiters.delete(uri);
        clearTimeout(timer);
        resolve(undefined);
      };
      const timer = setTimeout(() => {
        this.#waiters.delete(uri);
        cleanup();
        resolve(undefined);
      }, timeoutMs);
      signal?.addEventListener("abort", onAbort, { once: true });
      this.#waiters.set(uri, {
        resolve: (items) => {
          cleanup();
          clearTimeout(timer);
          resolve(items);
        },
        timer,
      });
    });
  }

  async #readLoop(proc: ReturnType<typeof Bun.spawn>): Promise<void> {
    if (!proc.stdout || typeof proc.stdout === "number") return;
    try {
      for await (const chunk of proc.stdout) {
        this.#buffer = Buffer.concat([this.#buffer, Buffer.from(chunk)]);
        this.#drainFrames();
      }
    } catch {}
    if (this.#proc === proc) {
      this.#proc = undefined;
      this.#initialized = false;
      this.#rejectAll("lsp exited");
    }
  }

  #drainFrames(): void {
    const separator = Buffer.from("\r\n\r\n");
    while (true) {
      const headerEnd = this.#buffer.indexOf(separator);
      if (headerEnd < 0) return;
      const header = this.#buffer.subarray(0, headerEnd).toString("utf8");
      const length = parseContentLength(header);
      if (length === undefined) {
        this.#buffer = this.#buffer.subarray(headerEnd + 4);
        continue;
      }
      const bodyStart = headerEnd + 4;
      if (this.#buffer.length < bodyStart + length) return;
      const payload = this.#buffer.subarray(bodyStart, bodyStart + length).toString("utf8");
      this.#buffer = this.#buffer.subarray(bodyStart + length);
      this.#handleMessage(payload);
    }
  }

  #handleMessage(payload: string): void {
    let parsed: unknown;
    try {
      parsed = JSON.parse(payload);
    } catch {
      return;
    }
    if (typeof parsed !== "object" || parsed === null) return;
    const msg = parsed as {
      id?: unknown;
      method?: unknown;
      params?: { uri?: unknown; diagnostics?: unknown };
      result?: unknown;
      error?: unknown;
    };
    if (typeof msg.id === "number") {
      const waiter = this.#responses.get(msg.id);
      if (!waiter) return;
      this.#responses.delete(msg.id);
      clearTimeout(waiter.timer);
      if (msg.error !== undefined) waiter.reject(new Error("lsp request error"));
      else waiter.resolve(msg.result);
      return;
    }
    if (
      msg.method === "textDocument/publishDiagnostics" &&
      typeof msg.params?.uri === "string" &&
      Array.isArray(msg.params.diagnostics)
    ) {
      const waiter = this.#waiters.get(msg.params.uri);
      if (!waiter) return;
      this.#waiters.delete(msg.params.uri);
      let filePath = msg.params.uri;
      try {
        filePath = fileURLToPath(msg.params.uri);
      } catch {}
      const items = (msg.params.diagnostics as RawLspDiagnostic[])
        .filter(
          (diag) =>
            (diag.severity === 1 || diag.severity === 2) && typeof diag.message === "string",
        )
        .map((diag) => ({
          file: filePath,
          line: (typeof diag.range?.start?.line === "number" ? diag.range.start.line : 0) + 1,
          column:
            (typeof diag.range?.start?.character === "number" ? diag.range.start.character : 0) + 1,
          severity: (diag.severity === 2 ? "warning" : "error") as "error" | "warning",
          ...(diag.code !== undefined ? { code: String(diag.code) } : {}),
          source: typeof diag.source === "string" ? diag.source : this.spec.id,
          message: diag.message ?? "LSP error",
        }));
      waiter.resolve(items);
    }
  }

  #writeFrame(message: Record<string, unknown>): void {
    const stdin = this.#proc?.stdin;
    if (!stdin || typeof stdin === "number") throw new Error("lsp stdin unavailable");
    const body = JSON.stringify({ jsonrpc: "2.0", ...message });
    const bytes = Buffer.byteLength(body, "utf8");
    settleChildPipe(() => stdin.write(`Content-Length: ${bytes}\r\n\r\n${body}`));
  }

  #notify(method: string, params: Record<string, unknown>): void {
    this.#writeFrame({ method, params });
  }

  #request(
    method: string,
    params: Record<string, unknown>,
    timeoutMs: number,
    signal?: AbortSignal,
  ): Promise<unknown> {
    this.#id += 1;
    const id = this.#id;
    return new Promise((resolve, reject) => {
      const cleanup = () => signal?.removeEventListener("abort", onAbort);
      const onAbort = () => {
        this.#responses.delete(id);
        clearTimeout(timer);
        reject(new Error("aborted"));
      };
      const timer = setTimeout(() => {
        this.#responses.delete(id);
        cleanup();
        reject(new Error("lsp timeout"));
      }, timeoutMs);
      signal?.addEventListener("abort", onAbort, { once: true });
      this.#responses.set(id, {
        resolve: (value) => {
          cleanup();
          resolve(value);
        },
        reject: (err) => {
          cleanup();
          reject(err);
        },
        timer,
      });
      try {
        this.#writeFrame({ id, method, params });
      } catch (err) {
        this.#responses.delete(id);
        clearTimeout(timer);
        cleanup();
        reject(err instanceof Error ? err : new Error(String(err)));
      }
    });
  }

  #rejectAll(reason: string): void {
    for (const entry of this.#responses.values()) {
      clearTimeout(entry.timer);
      entry.reject(new Error(reason));
    }
    this.#responses.clear();
    for (const waiter of this.#waiters.values()) waiter.resolve(undefined);
    this.#waiters.clear();
  }

  async #reset(): Promise<void> {
    const proc = this.#proc;
    this.#proc = undefined;
    this.#initialized = false;
    this.#versions.clear();
    this.#rejectAll("lsp reset");
    if (proc) {
      try {
        proc.kill();
      } catch {}
    }
  }

  async dispose(): Promise<void> {
    this.#disposed = true;
    const proc = this.#proc;
    await this.#reset();
    if (proc) await endProcess(proc);
  }
}
