import { type AtlasBoard, AtlasBoardMetaSchema, AtlasCardSchema } from "../../../../shared/atlas";
import { t } from "../i18n.svelte";
import { buildNewBoard } from "../kanban/operations";
import type { KanbanStore } from "../kanban/store.svelte";
import {
  KANBAN_STORAGE_KEY,
  type KanbanBoard,
  KanbanBoardSchema,
  KanbanStateSchema,
} from "../kanban/types";
import { toast } from "../toast.svelte";
import { type AtlasSpace, api } from "./api";

export async function migrate() {
  const raw = localStorage.getItem(KANBAN_STORAGE_KEY);
  if (!raw) return;
  const state = KanbanStateSchema.parse(JSON.parse(raw));
  if (!state.boards.length) return;
  await api("atlas.import.kanban", { state });
  localStorage.removeItem(KANBAN_STORAGE_KEY);
  toast.show(t("Your boards moved to Atlas"));
}

export function newBoard(name: string) {
  return AtlasBoardMetaSchema.parse(
    buildNewBoard({ name, scope: { kind: "all" } }, name, {
      backlog: t("Backlog"),
      active: t("In Progress"),
      review: t("Review"),
      done: t("Done"),
    }),
  );
}

export class BoardFiles {
  #revisions = new Map<string, string>();
  /** Of the shown board's `board.json`. */
  #revision: string | undefined;
  #pending = Promise.resolve();
  #generation = 0;
  constructor(
    private kanban: KanbanStore,
    private cwd: () => string | undefined,
    private fail: (error: unknown) => void,
    private icon: () => string,
  ) {}
  /** Resolves to the board that is now shown, or nothing when a newer load replaced it. */
  async load(space: AtlasSpace, path: string) {
    const generation = ++this.#generation;
    const cwd = this.cwd();
    await this.#pending;
    const board = await api("atlas.board.get", { space, path });
    if (generation !== this.#generation || cwd !== this.cwd()) return;
    const current = this.kanban.boards.find((b) => b.id === board.id);
    const view = KanbanBoardSchema.parse({
      ...board,
      scope:
        current?.scope ?? (space === "project" ? { kind: "project", path: cwd } : { kind: "all" }),
      cards: board.cards.map((card) => ({ ...card, columnId: card.status })),
    });
    // ponytail: AtlasCard has no position. Preserve drag order through refresh until the contract stores positions.
    if (current) {
      const order = new Map(current.cards.map((card, index) => [card.id, index]));
      view.cards.sort((a, b) => (order.get(a.id) ?? order.size) - (order.get(b.id) ?? order.size));
    }
    this.#revision = board.revision;
    this.#revisions.clear();
    for (const card of board.cards) if (card.revision) this.#revisions.set(card.id, card.revision);
    this.kanban.activeBoardId = board.id;
    this.kanban.boards = [view];
    this.kanban.persist = (before, after) => {
      this.#generation++;
      this.#pending = this.#pending
        .then(async () => {
          if (this.cwd() !== cwd && space === "project")
            throw new Error(t("Could not open project. Select the folder again."));
          await this.save(board, before, after);
        })
        .catch((error) => {
          this.fail(error);
        });
    };
    return board;
  }
  private async save({ space, path }: AtlasBoard, before: KanbanBoard, after: KanbanBoard) {
    if (before.name !== after.name || before.columns !== after.columns) {
      // The kanban model has no icon, so it is added back to what it saves.
      const meta = AtlasBoardMetaSchema.parse({
        ...after,
        icon: this.icon() || undefined,
        revision: this.#revision,
      });
      this.#revision = (await api("atlas.board.save", { space, path, board: meta })).revision;
    }
    for (const card of before.cards) {
      if (after.cards.some((c) => c.id === card.id)) continue;
      await api("atlas.card.delete", { space, board: path, id: card.id });
      this.#revisions.delete(card.id);
    }
    for (const card of after.cards) {
      if (before.cards.includes(card)) continue;
      const saved = await api("atlas.card.save", {
        space,
        board: path,
        card: AtlasCardSchema.parse({
          ...card,
          status: card.columnId,
          revision: this.#revisions.get(card.id) ?? card.revision,
        }),
      });
      this.#revisions.set(card.id, saved.revision);
    }
  }
}
