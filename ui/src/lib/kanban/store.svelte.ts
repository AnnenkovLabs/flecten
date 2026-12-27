import type { ContextReference } from "../composer/context-types";
import { inlineImageMentions } from "../composer/images";
import { t } from "../i18n.svelte";
import { errorMessage } from "../run-errors";
import { toast } from "../toast.svelte";
import type { Project, ReasoningChoice } from "../types";
import {
  applyBoardUpdate,
  applyCardMove,
  applyCardPatch,
  buildNewBoard,
  buildNewCard,
  type CreateCardInput,
  type UpdateCardPatch,
} from "./operations";
import {
  type BoardScope,
  columnForRole,
  createInitialState,
  type KanbanBoard,
  type KanbanCard,
  type KanbanColumn,
} from "./types";

export interface StartChatPayload {
  projectPath: string | null;
  prompt: string;
  attachments: string[];
  inlineImages: ReturnType<typeof inlineImageMentions>;
  contexts: ContextReference[];
  provider: string | null;
  model: string | null;
  reasoning: ReasoningChoice | null;
  variant: string | null;
}

export interface KanbanHost {
  currentCwd: () => string | null;
  isProjectless: () => boolean;
  projects: () => Project[];
  isIdeDirty: () => boolean;
  startChat: (payload: StartChatPayload) => Promise<string | null>;
  openSession: (projectPath: string | null, sessionId: string) => Promise<void>;
}

export type { CreateCardInput, UpdateCardPatch };

export class KanbanStore {
  boards = $state<KanbanBoard[]>([]);
  activeBoardId = $state<string | null>(null);

  persist?: (before: KanbanBoard, after: KanbanBoard) => void;
  constructor(private readonly host: KanbanHost) {
    const initial = createInitialState();
    this.boards = initial.boards;
    this.activeBoardId = initial.activeBoardId;
  }

  get activeBoard(): KanbanBoard {
    const found = this.boards.find((b) => b.id === this.activeBoardId) ?? this.boards[0];
    if (found) return found;
    return buildNewBoard({ name: "Workspace", scope: { kind: "all" } }, "Workspace", {
      backlog: t("Backlog"),
      active: t("In Progress"),
      review: t("Review"),
      done: t("Done"),
    });
  }

  selectBoard(id: string): void {
    if (!this.boards.some((b) => b.id === id)) return;
    this.activeBoardId = id;
  }

  createBoard(input: { name: string; scope: BoardScope; columns?: KanbanColumn[] }): KanbanBoard {
    const board = buildNewBoard(input, t("Untitled board"), {
      backlog: t("Backlog"),
      active: t("In Progress"),
      review: t("Review"),
      done: t("Done"),
    });
    this.boards = [...this.boards, board];
    this.activeBoardId = board.id;
    return board;
  }

  updateBoard(
    boardId: string,
    patch: { name?: string; scope?: BoardScope; columns?: KanbanColumn[] },
  ): void {
    this.#patchBoard(boardId, (board) => applyBoardUpdate(board, patch));
  }

  deleteBoard(boardId: string): void {
    if (this.boards.length <= 1) return;
    this.boards = this.boards.filter((b) => b.id !== boardId);
    if (this.activeBoardId === boardId) this.activeBoardId = this.boards[0]?.id ?? null;
  }

  createCard(boardId: string, input: CreateCardInput): KanbanCard | null {
    const board = this.boards.find((b) => b.id === boardId);
    if (!board) return null;
    const card = buildNewCard(board, input, this.host.currentCwd(), this.host.projects());
    if (!card) return null;
    this.#patchBoard(boardId, (current) => ({
      ...current,
      cards: [...current.cards, card],
      updatedAt: card.updatedAt,
    }));
    return card;
  }

  updateCard(boardId: string, cardId: string, patch: UpdateCardPatch): void {
    this.#patchCard(boardId, cardId, (card) => applyCardPatch(card, patch));
  }

  deleteCard(boardId: string, cardId: string): void {
    this.#patchBoard(boardId, (board) => ({
      ...board,
      cards: board.cards.filter((c) => c.id !== cardId),
      updatedAt: new Date().toISOString(),
    }));
  }

  moveCard(boardId: string, cardId: string, targetColumnId: string, beforeCardId?: string): void {
    this.#patchBoard(boardId, (board) =>
      applyCardMove(board, cardId, targetColumnId, beforeCardId),
    );
  }

  /** Cards whose chat is on its way: a second press would pay for a second run. */
  #starting = new Set<string>();

  async openInChat(boardId: string, cardId: string): Promise<boolean> {
    const board = this.boards.find((b) => b.id === boardId);
    const card = board?.cards.find((c) => c.id === cardId);
    if (!board || !card || this.#starting.has(cardId)) return false;
    try {
      if (card.sessionId) {
        await this.host.openSession(card.projectPath, card.sessionId);
        return true;
      }
      if (this.#needsProjectSwitch(card.projectPath) && this.host.isIdeDirty()) {
        toast.show(t("Save or close modified files in the IDE before switching projects"));
        return false;
      }
      this.#starting.add(cardId);
      const prompt = card.description ? `${card.title}\n\n${card.description}` : card.title;
      const attachments = [...card.attachments];
      for (const mention of card.mentions) {
        if (
          (mention.kind === "file" || mention.kind === "folder" || mention.kind === "image") &&
          !attachments.includes(mention.path)
        ) {
          attachments.push(mention.path);
        }
      }
      const contexts = card.mentions.flatMap((mention) =>
        mention.context ? [mention.context] : [],
      );
      const sessionId = await this.host.startChat({
        projectPath: card.projectPath,
        prompt,
        attachments,
        inlineImages: inlineImageMentions(card.mentions, prompt.length - card.description.length),
        contexts,
        provider: card.provider,
        model: card.model,
        reasoning: card.reasoning,
        variant: card.variant,
      });
      if (!sessionId) return false;
      const activeColumn = columnForRole(board, "active");
      const currentCol = board.columns.find((c) => c.id === card.columnId);
      const nextColumnId =
        activeColumn && currentCol?.role === "backlog" ? activeColumn.id : card.columnId;
      this.#patchCard(boardId, cardId, (current) => ({
        ...current,
        columnId: nextColumnId,
        sessionId,
        updatedAt: new Date().toISOString(),
      }));
      return true;
    } catch (error) {
      toast.error(t("Could not open chat: {0}", [errorMessage(error)]));
      return false;
    } finally {
      // A card that got its chat opens it from now on, so only a failed start reaches here again.
      this.#starting.delete(cardId);
    }
  }

  #needsProjectSwitch(targetPath: string | null): boolean {
    if (targetPath === null) return !this.host.isProjectless();
    return this.host.currentCwd() !== targetPath;
  }

  #patchBoard(boardId: string, update: (board: KanbanBoard) => KanbanBoard): void {
    this.boards = this.boards.map((board) => {
      if (board.id !== boardId) return board;
      const next = update(board);
      this.persist?.(board, next);
      return next;
    });
  }

  #patchCard(boardId: string, cardId: string, update: (card: KanbanCard) => KanbanCard): void {
    this.#patchBoard(boardId, (board) => ({
      ...board,
      cards: board.cards.map((card) => (card.id === cardId ? update(card) : card)),
    }));
  }
}
