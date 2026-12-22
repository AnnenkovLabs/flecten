import { existsSync } from "node:fs";
import { mkdir, readFile } from "node:fs/promises";
import { dirname } from "node:path";
import type { z } from "zod";
import type { AtlasBoardMeta, AtlasCard, AtlasDocument, LocalAtlasSpace } from "../../shared/atlas";
import { atomicWrite, renameWithRetry } from "../util/atomic";
import {
  type AgentCardSchema,
  boardMeta,
  boardPath,
  cardPath,
  readBoard,
  saveBoard,
  saveCard,
} from "./boards";
import { type Catalog, canvas, outdated, type ParsedFiles, scan } from "./catalog";
import {
  AtlasError,
  checkedPath,
  documentKind,
  locked,
  optionalText,
  revision,
  rootPath,
} from "./files";
import { filePage, writePage } from "./frontmatter";
import { pageNames } from "./links";
import type { Proposals } from "./proposals";
import { watchSpace } from "./watch";

export class Space {
  #catalog?: Promise<Catalog> | undefined;
  readonly #parsed: ParsedFiles = new Map();
  #watch?: ReturnType<typeof watchSpace>;

  constructor(
    readonly space: LocalAtlasSpace,
    readonly root: string,
    readonly project: string | null,
    readonly proposals: Proposals,
    readonly locks: string,
  ) {}

  watch(emit: (space: LocalAtlasSpace, paths: string[]) => void) {
    this.#watch = watchSpace(
      this.root,
      this.space,
      () => {
        this.#catalog = undefined;
      },
      emit,
    );
  }

  close() {
    this.#watch?.close();
  }

  changed(path: string) {
    this.#catalog = undefined;
    this.#watch?.changed(path);
  }

  catalog(signal: AbortSignal) {
    if (!this.#catalog) {
      const pending = scan(this.root, this.space, signal, this.#parsed);
      this.#catalog = pending;
      void pending.catch(() => {
        if (this.#catalog === pending) this.#catalog = undefined;
      });
    }
    return this.#catalog;
  }

  async read(path: string, signal: AbortSignal): Promise<AtlasDocument> {
    const kind = documentKind(path);
    const file = checkedPath(this.root, path);
    const text = await readFile(file, { encoding: "utf8", signal });
    const meta = kind === "page" ? (await filePage(path, file, text)).meta : undefined;
    if (!meta) canvas(text);
    const [catalog, proposals, stale] = await Promise.all([
      this.catalog(signal),
      this.proposals.list(signal, this.space, path),
      meta ? outdated(this.project, meta, signal) : [],
    ]);
    return {
      space: this.space,
      path,
      text,
      revision: revision(text),
      backlinks: meta ? catalog.backlinks(path, meta.title) : [],
      outdated: stale,
      proposals: proposals.length,
    };
  }

  #modify<T>(path: string, signal: AbortSignal, task: (file: string) => Promise<T>) {
    const file = checkedPath(this.root, path);
    return locked(file, this.locks, signal, async () => {
      const result = await task(checkedPath(this.root, path));
      this.changed(path);
      return result;
    });
  }

  write(path: string, text: string, expected: string | null, signal: AbortSignal) {
    return this.#write(path, text, signal, { expected });
  }

  agentWrite(path: string, text: string, sessionId: string, summary: string, signal: AbortSignal) {
    return this.#write(path, text, signal, { sessionId, summary });
  }

  #write(
    path: string,
    text: string,
    signal: AbortSignal,
    request: { expected: string | null } | { sessionId: string; summary: string },
  ) {
    const kind = documentKind(path);
    return this.#modify(path, signal, async (file) => {
      const base = await optionalText(file, signal);
      const current = base === undefined ? null : revision(base);
      if ("expected" in request && request.expected !== current)
        throw new AtlasError(request.expected === null ? "exists" : "conflict", current);
      const agent = "sessionId" in request;
      const previous =
        kind === "page" && base !== undefined ? (await filePage(path, file, base)).meta : undefined;
      if (agent && previous?.author === "user" && base !== undefined) {
        const proposal = await this.proposals.add(
          {
            ...request,
            path,
            space: this.space,
            base,
            baseRevision: current,
            text,
          },
          signal,
        );
        return { proposal };
      }
      const next =
        kind === "page"
          ? writePage(path, text, agent ? "agent" : "user", previous)
          : JSON.stringify(canvas(text), null, 2);
      await atomicWrite(file, next, undefined, signal);
      return { revision: revision(next) };
    });
  }

  link(path: string, sessionId: string, signal: AbortSignal) {
    if (documentKind(path) !== "page") throw new AtlasError("invalid_path");
    return this.#modify(path, signal, async (file) => {
      const text = await readFile(file, { encoding: "utf8", signal });
      const { meta } = await filePage(path, file, text);
      const sessions = [...new Set([...(meta.sessions ?? []), sessionId])];
      await atomicWrite(
        file,
        writePage(path, text, meta.author, meta, { sessions }),
        undefined,
        signal,
      );
      return {};
    });
  }

  async move(from: string, to: string, signal: AbortSignal) {
    const target = checkedPath(this.root, to);
    const source = checkedPath(this.root, from);
    const catalog = await this.catalog(signal);
    const entry = catalog.entries.find((item) => item.path === from);
    if (!entry) throw new AtlasError("not_found");
    if (entry.kind === "board") boardPath(to);
    if ((entry.kind === "page" || entry.kind === "canvas") && documentKind(to) !== entry.kind)
      throw new AtlasError("invalid_path");
    const movedPath = (path: string) =>
      path === from || path.startsWith(`${from}/`) ? to + path.slice(from.length) : path;
    const rewrites = new Map<string, string>();
    for (const page of catalog.entries) {
      const next = movedPath(page.path);
      if (page.kind !== "page" || next === page.path) continue;
      for (const name of pageNames(page)) rewrites.set(`[[${name}]]`, `[[${next.slice(0, -3)}]]`);
    }
    await locked(source, this.locks, signal, async () => {
      if (existsSync(target)) throw new AtlasError("exists");
      await locked(target, this.locks, signal, async () => {
        if (existsSync(target)) throw new AtlasError("exists");
        await mkdir(dirname(target), { recursive: true });
        await renameWithRetry(source, target, signal);
        this.changed(from);
        this.changed(to);
      });
    });
    if (rewrites.size) {
      for (const [path, links] of catalog.pages) {
        if (![...links.wiki].some((name) => rewrites.has(`[[${name}]]`))) continue;
        const next = movedPath(path);
        await this.#modify(next, signal, async (file) => {
          const text = await readFile(file, { encoding: "utf8", signal });
          const { meta, body } = await filePage(path, file, text);
          let updated = body;
          for (const [before, after] of rewrites) updated = updated.replaceAll(before, after);
          await atomicWrite(
            file,
            writePage(next, text, meta.author, meta, { body: updated }),
            undefined,
            signal,
          );
        });
      }
    }
    return {};
  }

  trash(path: string, signal: AbortSignal) {
    return this.#modify(path, signal, async (file) => {
      const time = new Date().toISOString();
      const stamp = process.platform === "win32" ? time.replaceAll(":", "-") : time;
      const trash = checkedPath(rootPath(this.proposals.state, "atlas-trash"), stamp);
      const target = checkedPath(trash, path);
      await mkdir(dirname(target), { recursive: true });
      await renameWithRetry(file, target, signal);
      return {};
    });
  }

  board(path: string, signal: AbortSignal) {
    return readBoard(this.root, this.space, path, signal);
  }

  saveBoard(path: string, board: AtlasBoardMeta, signal: AbortSignal) {
    return this.#modify(`${boardPath(path)}/board.json`, signal, async () => {
      await saveBoard(this.root, path, board, signal);
      return {};
    });
  }

  async card(
    board: string,
    input: AtlasCard | z.infer<typeof AgentCardSchema>,
    signal: AbortSignal,
    sessionId?: string,
  ) {
    const id = input.id ?? crypto.randomUUID();
    const path = cardPath(board, id);
    const { columns } = await boardMeta(this.root, board, signal);
    // A card outside every column vanishes from the board.
    const { status } = input;
    if (sessionId !== undefined && status !== undefined && !columns.some((c) => c.id === status))
      throw new Error(
        `Unknown status "${status}". Use a column id: ${columns.map((c) => `${c.id} (${c.title})`).join(", ")}.`,
      );
    return this.#modify(path, signal, () =>
      saveCard(this.root, board, { ...input, id }, signal, sessionId),
    );
  }
}
