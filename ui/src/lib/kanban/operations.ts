import type { MentionSpan } from "../composer/prompt-document";
import type { Project, ReasoningChoice } from "../types";
import {
  type BoardScope,
  createDefaultBoard,
  defaultColumns,
  defaultProjectPathForBoard,
  type KanbanBoard,
  type KanbanCard,
  type KanbanColumn,
  type KanbanPriority,
  makeId,
  moveCardInList,
} from "./types";

export interface CreateCardInput {
  columnId: string;
  title: string;
  description?: string;
  mentions?: MentionSpan[];
  attachments?: string[];
  provider?: string | null;
  model?: string | null;
  reasoning?: ReasoningChoice | null;
  variant?: string | null;
  projectPath?: string | null;
  priority?: KanbanPriority;
  milestone?: string;
}

export interface UpdateCardPatch {
  columnId?: string;
  title?: string;
  description?: string;
  mentions?: MentionSpan[];
  attachments?: string[];
  provider?: string | null;
  model?: string | null;
  reasoning?: ReasoningChoice | null;
  variant?: string | null;
  projectPath?: string | null;
  priority?: KanbanPriority;
  milestone?: string;
  /** The pull request linked to the card; `null` unlinks it. */
  pullRequest?: KanbanCard["pullRequest"] | null;
}

export function buildNewBoard(
  input: { name: string; scope: BoardScope; columns?: KanbanColumn[] },
  fallbackTitle: string,
  columnLabels: { backlog: string; active: string; review: string; done: string },
): KanbanBoard {
  const name = input.name.trim() || fallbackTitle;
  const columns =
    input.columns && input.columns.length > 0 ? input.columns : defaultColumns(columnLabels);
  return createDefaultBoard(name, input.scope, columns);
}

export function applyBoardUpdate(
  board: KanbanBoard,
  patch: { name?: string; scope?: BoardScope; columns?: KanbanColumn[] },
): KanbanBoard {
  const nextColumns = patch.columns && patch.columns.length > 0 ? patch.columns : board.columns;
  const fallbackColumnId = nextColumns[0]?.id ?? board.columns[0]?.id ?? "backlog";
  const validIds = new Set(nextColumns.map((c) => c.id));
  const nextCards = board.cards.map((card) =>
    validIds.has(card.columnId) ? card : { ...card, columnId: fallbackColumnId },
  );
  return {
    ...board,
    name: patch.name !== undefined ? patch.name.trim() || board.name : board.name,
    scope: patch.scope ?? board.scope,
    columns: nextColumns,
    cards: nextCards,
    updatedAt: new Date().toISOString(),
  };
}

export function buildNewCard(
  board: KanbanBoard,
  input: CreateCardInput,
  currentCwd: string | null,
  projects: Project[],
): KanbanCard | null {
  const title = input.title.trim();
  if (!title) return null;
  const now = new Date().toISOString();
  const projectPath =
    input.projectPath !== undefined
      ? input.projectPath
      : defaultProjectPathForBoard(board, currentCwd, projects);
  return {
    id: makeId("card"),
    columnId: input.columnId,
    title,
    description: input.description ?? "",
    mentions: input.mentions ?? [],
    attachments: input.attachments ?? [],
    provider: input.provider ?? null,
    model: input.model ?? null,
    reasoning: input.reasoning ?? null,
    variant: input.variant ?? null,
    projectPath,
    milestone: input.milestone || undefined,
    priority: input.priority ?? "normal",
    sessionId: null,
    createdAt: now,
    updatedAt: now,
  };
}

/** What a form changed since it opened: the only fields it may write over the card as it is now. */
export function changedFields<T extends object>(opened: T, now: T): Partial<T> {
  const keys = (Object.keys(now) as (keyof T)[]).filter(
    (key) => JSON.stringify(now[key]) !== JSON.stringify(opened[key]),
  );
  return Object.fromEntries(keys.map((key) => [key, now[key]])) as Partial<T>;
}

export function applyCardPatch(card: KanbanCard, patch: UpdateCardPatch): KanbanCard {
  return {
    ...card,
    ...(patch.columnId !== undefined ? { columnId: patch.columnId } : {}),
    ...(patch.title !== undefined ? { title: patch.title.trim() || card.title } : {}),
    ...(patch.description !== undefined ? { description: patch.description } : {}),
    ...(patch.mentions !== undefined ? { mentions: patch.mentions } : {}),
    ...(patch.attachments !== undefined ? { attachments: patch.attachments } : {}),
    ...(patch.provider !== undefined ? { provider: patch.provider } : {}),
    ...(patch.model !== undefined ? { model: patch.model } : {}),
    ...(patch.reasoning !== undefined ? { reasoning: patch.reasoning } : {}),
    ...(patch.variant !== undefined ? { variant: patch.variant } : {}),
    ...(patch.projectPath !== undefined ? { projectPath: patch.projectPath } : {}),
    ...(patch.milestone !== undefined ? { milestone: patch.milestone || undefined } : {}),
    ...(patch.priority !== undefined ? { priority: patch.priority } : {}),
    ...(patch.pullRequest !== undefined ? { pullRequest: patch.pullRequest ?? undefined } : {}),
    updatedAt: new Date().toISOString(),
  };
}

export function applyCardMove(
  board: KanbanBoard,
  cardId: string,
  targetColumnId: string,
  beforeCardId?: string,
): KanbanBoard {
  return {
    ...board,
    cards: moveCardInList(board.cards, cardId, targetColumnId, beforeCardId),
    updatedAt: new Date().toISOString(),
  };
}
