import { existsSync } from "node:fs";
import { stat } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import {
  ATLAS_PERSONAL_DIR,
  ATLAS_PROJECT_DIR,
  type AtlasSearchHit,
  type LocalAtlasSpace,
} from "../../shared/atlas";
import { productEnv } from "../../shared/environment.cjs";
import { resolveStateRoot } from "../store/paths";
import { boardMeta, KanbanStateSchema, saveBoard, saveCard } from "./boards";
import { AtlasError, checkedPath, children, locked, rootPath, segment } from "./files";
import { wikiLinks } from "./links";
import { Proposals } from "./proposals";
import { Space } from "./space";

export class Atlas {
  readonly proposals: Proposals;
  readonly #spaces = new Map<LocalAtlasSpace, Space>();
  readonly #profile = productEnv("PROFILE")?.trim() || join(homedir(), ".flecten");

  constructor(cwd: string, project: string | null = cwd) {
    this.proposals = new Proposals(resolveStateRoot(cwd));
    if (project) this.#spaces.set("project", this.#project(project));
    this.#spaces.set(
      "personal",
      new Space(
        "personal",
        rootPath(this.#profile, ATLAS_PERSONAL_DIR),
        project,
        this.proposals,
        this.#profile,
      ),
    );
  }

  #project(project: string) {
    return new Space(
      "project",
      rootPath(project, ATLAS_PROJECT_DIR),
      project,
      this.proposals,
      this.#profile,
    );
  }

  watch(emit: (space: LocalAtlasSpace, paths: string[]) => void) {
    for (const space of this.#spaces.values()) space.watch(emit);
  }

  close() {
    for (const space of this.#spaces.values()) space.close();
  }

  space(key?: LocalAtlasSpace) {
    const value = this.#spaces.get(key ?? (this.#spaces.has("project") ? "project" : "personal"));
    if (!value) throw new AtlasError("invalid_path");
    return value;
  }

  async catalogs(signal: AbortSignal, key?: LocalAtlasSpace) {
    const spaces = key ? [this.space(key)] : [...this.#spaces.values()];
    return Promise.all(spaces.map((space) => space.catalog(signal)));
  }

  async search(query: string, signal: AbortSignal, key?: LocalAtlasSpace, limit = 30) {
    const catalogs = await this.catalogs(signal, key);
    const hits: AtlasSearchHit[] = [];
    for (const titles of [true, false])
      for (const catalog of catalogs)
        hits.push(...catalog.search(query, titles, limit - hits.length));
    return hits;
  }

  async mentions(prompt: string, signal: AbortSignal) {
    const names = new Set(wikiLinks(prompt));
    const files = new Set<string>();
    if (names.size) {
      for (const catalog of await this.catalogs(signal)) {
        for (const name of names) {
          const path = catalog.names.get(name);
          if (!path) continue;
          files.add(checkedPath(catalog.tree.root, path));
          names.delete(name);
        }
      }
    }
    return [...files].map((path) => ({ kind: "file" as const, path }));
  }

  accept(id: string, signal: AbortSignal, text?: string) {
    return this.proposals.resolve(id, signal, (proposal) =>
      this.space(proposal.space).write(
        proposal.path,
        text ?? proposal.text,
        proposal.baseRevision,
        signal,
      ),
    );
  }

  reject(id: string, signal: AbortSignal) {
    return this.proposals.resolve(id, signal, async (proposal) => {
      this.space(proposal.space).changed(proposal.path);
      return {};
    });
  }

  async importKanban(input: unknown, signal: AbortSignal) {
    const state = KanbanStateSchema.parse(typeof input === "string" ? JSON.parse(input) : input);
    const boards: { id: string; space: LocalAtlasSpace; path: string }[] = [];
    for (const { scope, cards, ...board } of state.boards) {
      signal.throwIfAborted();
      const project =
        scope.kind === "project" && (await stat(scope.path).catch(() => undefined))?.isDirectory()
          ? scope.path
          : undefined;
      const target = project ? this.#project(project) : this.space("personal");
      const root = target.root;
      const path = `boards/${segment(board.id)}`;
      const file = checkedPath(root, `${path}/board.json`);
      await locked(file, this.#profile, signal, async () => {
        for (const folder of await children(checkedPath(root, "boards"))) {
          if (!folder.isDirectory()) continue;
          const name = `boards/${folder.name}`;
          if (!existsSync(checkedPath(root, `${name}/board.json`))) continue;
          if ((await boardMeta(root, name, signal)).id === board.id) return;
        }
        if (existsSync(file)) throw new AtlasError("exists");
        for (const { columnId, prompt, ...card } of cards) {
          await saveCard(
            root,
            path,
            { ...card, status: columnId, description: card.description ?? prompt ?? "" },
            signal,
          );
        }
        await saveBoard(root, path, board, signal);
        boards.push({ id: board.id, space: target.space, path });
        const local = this.#spaces.get(target.space);
        if (local?.root === root) local.changed(path);
      });
    }
    return { boards };
  }
}
