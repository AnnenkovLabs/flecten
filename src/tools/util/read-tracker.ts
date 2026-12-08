import { statSync } from "node:fs";
import { stat } from "node:fs/promises";

function hash(content: string): string {
  const hasher = new Bun.CryptoHasher("sha256");
  hasher.update(content);
  return hasher.digest("hex");
}

function trackerKey(path: string, platform: NodeJS.Platform = process.platform): string {
  if (platform === "win32") return path.replaceAll("\\", "/").toLowerCase();
  if (platform === "darwin") return path.toLowerCase();
  return path;
}

export interface ExternalFileChange {
  readonly path: string;
  readonly status: "modified" | "deleted";
}

export class ReadTracker {
  readonly #hashes = new Map<string, string>();
  readonly #stats = new Map<string, { mtimeMs: number; size: number }>();
  readonly #paths = new Map<string, string>();
  readonly #touchOrder: string[] = [];
  readonly #shownSymbols = new Map<string, string>();
  readonly #shownRanges = new Map<string, string>();
  readonly #notifiedExternal = new Map<string, string>();
  readonly #seenInstructions = new Set<string>();
  readonly #platform: NodeJS.Platform;

  constructor(platform: NodeJS.Platform = process.platform) {
    this.#platform = platform;
  }

  record(path: string, content: string): void {
    const key = trackerKey(path, this.#platform);
    const nextHash = hash(content);
    const prevHash = this.#hashes.get(key);
    if (prevHash !== undefined && prevHash !== nextHash) {
      this.#clearSymbolsForPath(key);
      this.#clearRangesForPath(key);
    }
    this.#hashes.set(key, nextHash);
    this.#paths.set(key, path);
    try {
      const st = statSync(path);
      this.#stats.set(key, { mtimeMs: st.mtimeMs, size: st.size });
    } catch {
      this.#stats.delete(key);
    }
    this.#notifiedExternal.delete(key);
    const existingIdx = this.#touchOrder.indexOf(key);
    if (existingIdx >= 0) this.#touchOrder.splice(existingIdx, 1);
    this.#touchOrder.push(key);
  }

  forget(path: string): void {
    const key = trackerKey(path, this.#platform);
    this.#hashes.delete(key);
    this.#stats.delete(key);
    this.#paths.delete(key);
    this.#notifiedExternal.delete(key);
    const idx = this.#touchOrder.indexOf(key);
    if (idx >= 0) this.#touchOrder.splice(idx, 1);
    this.#clearSymbolsForPath(key);
    this.#clearRangesForPath(key);
  }

  clear(): void {
    this.#hashes.clear();
    this.#stats.clear();
    this.#paths.clear();
    this.#touchOrder.length = 0;
    this.#shownSymbols.clear();
    this.#shownRanges.clear();
    this.#notifiedExternal.clear();
    this.#seenInstructions.clear();
  }

  clearShownRanges(): void {
    this.#shownRanges.clear();
    this.#shownSymbols.clear();
  }

  /** Returns true the first time a scoped instruction path is seen in this session. */
  markInstructionSeen(path: string): boolean {
    const key = trackerKey(path, this.#platform);
    if (this.#seenInstructions.has(key)) return false;
    this.#seenInstructions.add(key);
    return true;
  }

  /** Returns up to `limit` most recently read or edited file paths (newest first). */
  recentPaths(limit = 5): string[] {
    const out: string[] = [];
    for (let i = this.#touchOrder.length - 1; i >= 0 && out.length < limit; i -= 1) {
      const key = this.#touchOrder[i];
      const path = key ? this.#paths.get(key) : undefined;
      if (path) out.push(path);
    }
    return out;
  }

  /**
   * Checks tracked files on disk for external modifications or deletions since they were last
   * read/edited by the agent. Each external hash is reported at most once until changed again.
   */
  async detectExternalChanges(limit = 20): Promise<ExternalFileChange[]> {
    const changes: ExternalFileChange[] = [];
    const candidates = this.recentPaths(limit);
    for (const fullPath of candidates) {
      const key = trackerKey(fullPath, this.#platform);
      const expected = this.#hashes.get(key);
      if (!expected) continue;
      let currentStat: { mtimeMs: number; size: number };
      try {
        const st = await stat(fullPath);
        currentStat = { mtimeMs: st.mtimeMs, size: st.size };
      } catch (error) {
        const code = (error as NodeJS.ErrnoException)?.code;
        if (code === "ENOENT" || code === "ENOTDIR") {
          if (this.#notifiedExternal.get(key) !== "__deleted__") {
            this.#notifiedExternal.set(key, "__deleted__");
            changes.push({ path: fullPath, status: "deleted" });
          }
        }
        continue;
      }
      const prevStat = this.#stats.get(key);
      if (
        prevStat !== undefined &&
        prevStat.mtimeMs === currentStat.mtimeMs &&
        prevStat.size === currentStat.size
      ) {
        continue;
      }
      let currentHash: string;
      try {
        currentHash = hash(await Bun.file(fullPath).text());
      } catch {
        continue;
      }
      this.#stats.set(key, currentStat);
      if (currentHash !== expected && this.#notifiedExternal.get(key) !== currentHash) {
        this.#notifiedExternal.set(key, currentHash);
        changes.push({ path: fullPath, status: "modified" });
      }
    }
    return changes;
  }

  /** True once the path was read or written in this session. */
  wasRead(path: string): boolean {
    return this.#hashes.has(trackerKey(path, this.#platform));
  }

  verify(path: string, content: string): "ok" | "unread" | "changed" {
    const stored = this.#hashes.get(trackerKey(path, this.#platform));
    if (!stored) return "unread";
    return stored === hash(content) ? "ok" : "changed";
  }

  /**
   * Checks whether an AST symbol block (`path`, `startLine..endLine`, `body`) was already
   * expanded in this session with identical contents; if not, records it.
   * Preserves 100% KV-cache append-only stability by only preventing duplicate expansion
   * in future tool outputs without mutating earlier messages.
   */
  markSymbolShown(path: string, startLine: number, endLine: number, body: string): boolean {
    const key = `${trackerKey(path, this.#platform)}:${startLine}-${endLine}`;
    const bodyHash = hash(body);
    if (this.#shownSymbols.get(key) === bodyHash) return true;
    this.#shownSymbols.set(key, bodyHash);
    return false;
  }

  /** Returns true if this exact line range was already shown with identical file content. */
  wasRangeShown(path: string, startLine: number, endLine: number, content: string): boolean {
    const key = `${trackerKey(path, this.#platform)}:${startLine}-${endLine}`;
    return this.#shownRanges.get(key) === hash(content);
  }

  markRangeShown(path: string, startLine: number, endLine: number, content: string): void {
    const key = `${trackerKey(path, this.#platform)}:${startLine}-${endLine}`;
    this.#shownRanges.set(key, hash(content));
  }

  #clearSymbolsForPath(path: string): void {
    const prefix = `${path}:`;
    for (const key of this.#shownSymbols.keys()) {
      if (key.startsWith(prefix)) this.#shownSymbols.delete(key);
    }
  }

  #clearRangesForPath(path: string): void {
    const prefix = `${path}:`;
    for (const key of this.#shownRanges.keys()) {
      if (key.startsWith(prefix)) this.#shownRanges.delete(key);
    }
  }
}
