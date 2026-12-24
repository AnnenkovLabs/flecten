import { existsSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { settleChildPipe } from "../../util/child-pipe";
import { endProcess } from "../../util/end-process";
import { isObject } from "../../util/json";
import type { DiagnosticItem } from "./types";

const COLD_TIMEOUT_MS = 4_000;
const WARM_TIMEOUT_MS = 1_500;
const MAX_FAILURES = 2;

interface PendingRequest {
  resolve(value: unknown): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
}

interface TsDiagnosticRaw {
  start?: { line?: number; offset?: number };
  text?: string;
  code?: number;
  category?: string;
}

function resolveTsServerCommand(cwd: string): string[] | undefined {
  const hasConfig =
    existsSync(join(cwd, "tsconfig.json")) || existsSync(join(cwd, "jsconfig.json"));
  if (!hasConfig) return undefined;
  const localScript = join(cwd, "node_modules", "typescript", "lib", "tsserver.js");
  if (existsSync(localScript)) {
    const runtime = Bun.which("node") ?? Bun.which("bun");
    if (runtime) return [runtime, localScript, "--disableAutomaticTypingAcquisition"];
  }
  const globalBin = Bun.which("tsserver");
  if (globalBin) return [globalBin, "--disableAutomaticTypingAcquisition"];
  return undefined;
}

/** Persistent warm TypeScript tsserver client speaking framed JSON over stdio. */
export class TsServerClient {
  #proc: ReturnType<typeof Bun.spawn> | undefined;
  #seq = 0;
  #pending = new Map<number, PendingRequest>();
  #opened = new Set<string>();
  #buffer = Buffer.alloc(0);
  #failures = 0;
  #disposed = false;
  #warm = false;
  #queue: Promise<void> = Promise.resolve();

  constructor(private readonly cwd: string) {}

  isAvailable(): boolean {
    if (this.#disposed || this.#failures >= MAX_FAILURES) return false;
    return resolveTsServerCommand(this.cwd) !== undefined;
  }

  async check(
    file: string,
    content: string,
    signal?: AbortSignal,
  ): Promise<DiagnosticItem[] | undefined> {
    if (!this.isAvailable() || signal?.aborted) return undefined;
    let output: DiagnosticItem[] | undefined;
    const task = this.#queue.then(async () => {
      output = await this.#checkSerialized(file, content, signal);
    });
    this.#queue = task.catch(() => undefined);
    await task;
    return output;
  }

  async queryLsp(
    file: string,
    content: string,
    method: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<unknown> {
    if (!this.isAvailable() || signal?.aborted) return undefined;
    let output: unknown;
    const task = this.#queue.then(async () => {
      output = await this.#queryLspSerialized(file, content, method, params, signal);
    });
    this.#queue = task.catch(() => undefined);
    await task;
    return output;
  }

  async #queryLspSerialized(
    file: string,
    content: string,
    method: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<unknown> {
    if (!this.isAvailable() || signal?.aborted) return undefined;
    if (!this.#ensureStarted()) return undefined;
    const timeout = this.#warm ? WARM_TIMEOUT_MS : COLD_TIMEOUT_MS;
    try {
      if (this.#opened.has(file)) {
        this.#sendNotification("close", { file });
        this.#opened.delete(file);
      }
      this.#sendNotification("open", { file, fileContent: content });
      this.#opened.add(file);
      const pos = isObject(params.position) ? params.position : undefined;
      const line = typeof pos?.line === "number" ? pos.line + 1 : 1;
      const offset = typeof pos?.character === "number" ? pos.character + 1 : 1;
      if (method === "textDocument/definition" || method === "textDocument/implementation") {
        const command = method === "textDocument/implementation" ? "implementation" : "definition";
        const body = await this.#request(command, { file, line, offset }, timeout, signal);
        this.#warm = true;
        this.#failures = 0;
        return mapTsLocations(body);
      }
      if (method === "textDocument/references") {
        const body = await this.#request("references", { file, line, offset }, timeout, signal);
        this.#warm = true;
        this.#failures = 0;
        const refs = isObject(body) && Array.isArray(body.refs) ? body.refs : [];
        return mapTsLocations(refs);
      }
      if (method === "textDocument/hover") {
        const body = await this.#request("quickinfo", { file, line, offset }, timeout, signal);
        this.#warm = true;
        this.#failures = 0;
        if (!isObject(body) || typeof body.displayString !== "string") return null;
        const docs =
          typeof body.documentation === "string" && body.documentation
            ? `\n\n${body.documentation}`
            : "";
        return { contents: { value: `\`\`\`ts\n${body.displayString}\n\`\`\`${docs}` } };
      }
      if (method === "textDocument/documentSymbol") {
        const body = await this.#request("navtree", { file }, timeout, signal);
        this.#warm = true;
        this.#failures = 0;
        return mapTsNavTree(body);
      }
      if (method === "workspace/symbol") {
        const query = typeof params.query === "string" ? params.query : "";
        const body = await this.#request(
          "navto",
          { searchValue: query, file, maxResultCount: 80 },
          timeout,
          signal,
        );
        this.#warm = true;
        this.#failures = 0;
        return mapTsNavTo(body);
      }
      return undefined;
    } catch {
      this.#failures += 1;
      await this.#restart();
      return undefined;
    }
  }

  async #checkSerialized(
    file: string,
    content: string,
    signal?: AbortSignal,
  ): Promise<DiagnosticItem[] | undefined> {
    if (!this.isAvailable() || signal?.aborted) return undefined;
    if (!this.#ensureStarted()) return undefined;
    const timeout = this.#warm ? WARM_TIMEOUT_MS : COLD_TIMEOUT_MS;
    try {
      if (this.#opened.has(file)) {
        this.#sendNotification("close", { file });
        this.#opened.delete(file);
      }
      this.#sendNotification("open", { file, fileContent: content });
      this.#opened.add(file);
      const syntactic = (await this.#request(
        "syntacticDiagnosticsSync",
        { file },
        timeout,
        signal,
      )) as TsDiagnosticRaw[] | undefined;
      const semantic = (await this.#request(
        "semanticDiagnosticsSync",
        { file },
        timeout,
        signal,
      )) as TsDiagnosticRaw[] | undefined;
      this.#warm = true;
      this.#failures = 0;
      const combined = [...(syntactic ?? []), ...(semantic ?? [])];
      return combined
        .filter((item) => item.category === "error" && typeof item.text === "string")
        .map((item) => ({
          file,
          line: typeof item.start?.line === "number" ? item.start.line : 1,
          column: typeof item.start?.offset === "number" ? item.start.offset : 1,
          ...(typeof item.code === "number" ? { code: `TS${item.code}` } : {}),
          source: "tsserver",
          message: item.text ?? "TypeScript error",
        }));
    } catch {
      this.#failures += 1;
      await this.#restart();
      return undefined;
    }
  }

  #ensureStarted(): boolean {
    if (this.#proc) return true;
    const cmd = resolveTsServerCommand(this.cwd);
    if (!cmd) return false;
    try {
      this.#proc = Bun.spawn({
        cmd,
        cwd: this.cwd,
        stdin: "pipe",
        stdout: "pipe",
        stderr: "ignore",
      });
    } catch {
      this.#failures = MAX_FAILURES;
      return false;
    }
    this.#buffer = Buffer.alloc(0);
    this.#opened.clear();
    this.#warm = false;
    void this.#readLoop(this.#proc);
    return true;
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
      this.#rejectPending("tsserver exited");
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
      type?: unknown;
      request_seq?: unknown;
      success?: unknown;
      body?: unknown;
    };
    if (msg.type !== "response" || typeof msg.request_seq !== "number") return;
    const entry = this.#pending.get(msg.request_seq);
    if (!entry) return;
    this.#pending.delete(msg.request_seq);
    clearTimeout(entry.timer);
    if (msg.success === false) entry.reject(new Error("tsserver request failed"));
    else entry.resolve(msg.body);
  }

  #writeLine(payload: Record<string, unknown>): void {
    const stdin = this.#proc?.stdin;
    if (!stdin || typeof stdin === "number") throw new Error("tsserver stdin unavailable");
    settleChildPipe(() => stdin.write(`${JSON.stringify(payload)}\n`));
  }

  #sendNotification(command: string, args: Record<string, unknown>): void {
    this.#seq += 1;
    this.#writeLine({ seq: this.#seq, type: "request", command, arguments: args });
  }

  #request(
    command: string,
    args: Record<string, unknown>,
    timeoutMs: number,
    signal?: AbortSignal,
  ): Promise<unknown> {
    this.#seq += 1;
    const seq = this.#seq;
    return new Promise((resolve, reject) => {
      const cleanup = () => {
        signal?.removeEventListener("abort", onAbort);
      };
      const onAbort = () => {
        this.#pending.delete(seq);
        clearTimeout(timer);
        reject(new Error("aborted"));
      };
      const timer = setTimeout(() => {
        this.#pending.delete(seq);
        cleanup();
        reject(new Error("tsserver timeout"));
      }, timeoutMs);
      signal?.addEventListener("abort", onAbort, { once: true });
      this.#pending.set(seq, {
        resolve: (value) => {
          cleanup();
          resolve(value);
        },
        reject: (error) => {
          cleanup();
          reject(error);
        },
        timer,
      });
      try {
        this.#writeLine({ seq, type: "request", command, arguments: args });
      } catch (error) {
        this.#pending.delete(seq);
        clearTimeout(timer);
        cleanup();
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  #rejectPending(reason: string): void {
    for (const entry of this.#pending.values()) {
      clearTimeout(entry.timer);
      entry.reject(new Error(reason));
    }
    this.#pending.clear();
  }

  async #restart(): Promise<void> {
    const proc = this.#proc;
    this.#proc = undefined;
    this.#opened.clear();
    this.#warm = false;
    this.#rejectPending("tsserver restarted");
    if (proc) {
      try {
        proc.kill();
      } catch {}
    }
  }

  async dispose(): Promise<void> {
    this.#disposed = true;
    const proc = this.#proc;
    this.#proc = undefined;
    this.#opened.clear();
    this.#rejectPending("tsserver disposed");
    if (proc) {
      try {
        this.#writeLine({ seq: ++this.#seq, type: "request", command: "exit" });
      } catch {}
      await endProcess(proc);
    }
  }
}

function mapTsSpan(start: unknown): { start: { line: number; character: number } } {
  const s = isObject(start) ? start : {};
  return {
    start: {
      line: Math.max(0, (typeof s.line === "number" ? s.line : 1) - 1),
      character: Math.max(0, (typeof s.offset === "number" ? s.offset : 1) - 1),
    },
  };
}

function mapTsLocations(
  raw: unknown,
): Array<{ uri: string; range: { start: { line: number; character: number } } }> {
  if (!Array.isArray(raw)) return [];
  const out: Array<{ uri: string; range: { start: { line: number; character: number } } }> = [];
  for (const item of raw) {
    if (!isObject(item) || typeof item.file !== "string") continue;
    out.push({ uri: pathToFileURL(item.file).href, range: mapTsSpan(item.start) });
  }
  return out;
}

function mapTsNavTree(raw: unknown): unknown[] {
  if (!isObject(raw)) return [];
  const convert = (node: Record<string, unknown>): Record<string, unknown> => {
    const spans = Array.isArray(node.spans) ? node.spans : [];
    const first = isObject(spans[0]) ? spans[0] : {};
    const children = Array.isArray(node.childItems)
      ? node.childItems.filter(isObject).map(convert)
      : [];
    return {
      name: typeof node.text === "string" ? node.text : "",
      ...(typeof node.kind === "string" ? { detail: node.kind } : {}),
      range: mapTsSpan(first.start),
      ...(children.length > 0 ? { children } : {}),
    };
  };
  if (raw.text === "<global>" && Array.isArray(raw.childItems)) {
    return raw.childItems.filter(isObject).map(convert);
  }
  return [convert(raw)];
}

function mapTsNavTo(raw: unknown): unknown[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter(isObject)
    .filter((entry) => typeof entry.name === "string" && typeof entry.file === "string")
    .map((entry) => ({
      name: entry.name,
      location: { uri: pathToFileURL(entry.file as string).href, range: mapTsSpan(entry.start) },
    }));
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
