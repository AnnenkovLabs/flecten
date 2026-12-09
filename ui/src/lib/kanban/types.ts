import { z } from "zod";
import type { ContextReference } from "../composer/context-types";
import type { MentionSpan } from "../composer/prompt-document";
import type { Project, ReasoningChoice } from "../types";

export const KANBAN_STORAGE_KEY = "flecten.kanban.v1";

export const BoardScopeSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("all") }),
  z.object({ kind: z.literal("project"), path: z.string() }),
  z.object({ kind: z.literal("projects"), paths: z.array(z.string()) }),
]);
export type BoardScope = z.infer<typeof BoardScopeSchema>;

export const KanbanPrioritySchema = z.enum(["low", "normal", "high"]);
export type KanbanPriority = z.infer<typeof KanbanPrioritySchema>;

const MentionSpanSchema = z.object({
  start: z.number().int().nonnegative(),
  end: z.number().int().nonnegative(),
  path: z.string(),
  kind: z.enum([
    "file",
    "folder",
    "image",
    "selection",
    "symbol",
    "task",
    "pull-request",
    "mcp-resource",
  ]),
  label: z.string().optional(),
  context: z.custom<ContextReference>((val) => val !== null && typeof val === "object").optional(),
});

const ReasoningSchema = z.enum([
  "auto",
  "none",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
]);

export const KanbanCardSchema = z
  .object({
    id: z.string().min(1),
    columnId: z.string().min(1),
    title: z.string().min(1).max(160),
    description: z.string().max(8000).optional(),
    prompt: z.string().max(8000).optional(),
    mentions: z.array(MentionSpanSchema).default([]),
    attachments: z.array(z.string()).default([]),
    provider: z.string().nullable().default(null),
    model: z.string().nullable().default(null),
    reasoning: ReasoningSchema.nullable().default(null),
    variant: z.string().nullable().default(null),
    projectPath: z.string().nullable().default(null),
    priority: KanbanPrioritySchema.default("normal"),
    sessionId: z.string().nullable().default(null),
    createdAt: z.string(),
    updatedAt: z.string(),
  })
  .transform(({ description, prompt, mentions, ...rest }) => ({
    ...rest,
    description: description ?? prompt ?? "",
    mentions: mentions as MentionSpan[],
  }));

export type KanbanCard = z.output<typeof KanbanCardSchema>;
export type KanbanCardModel = {
  provider: string | null;
  model: string | null;
  reasoning: ReasoningChoice | null;
  variant: string | null;
};

export const KanbanColumnRoleSchema = z.enum(["backlog", "active", "review", "done", "custom"]);
export type KanbanColumnRole = z.infer<typeof KanbanColumnRoleSchema>;

export const KanbanColumnSchema = z.object({
  id: z.string().min(1),
  title: z.string().min(1).max(60),
  role: KanbanColumnRoleSchema.default("custom"),
});
export type KanbanColumn = z.infer<typeof KanbanColumnSchema>;

export const KanbanBoardSchema = z.object({
  id: z.string().min(1),
  name: z.string().min(1).max(80),
  scope: BoardScopeSchema,
  columns: z.array(KanbanColumnSchema).min(1),
  cards: z.array(KanbanCardSchema).default([]),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type KanbanBoard = z.output<typeof KanbanBoardSchema>;

export const KanbanStateSchema = z.object({
  version: z.literal(1),
  activeBoardId: z.string().nullable(),
  boards: z.array(KanbanBoardSchema),
});
export type KanbanState = z.output<typeof KanbanStateSchema>;

export function makeId(prefix: string): string {
  const rand = Math.random().toString(36).slice(2, 8);
  return `${prefix}-${Date.now().toString(36)}-${rand}`;
}

export function defaultColumns(labels?: {
  backlog: string;
  active: string;
  review: string;
  done: string;
}): KanbanColumn[] {
  return [
    { id: "backlog", title: labels?.backlog ?? "Backlog", role: "backlog" },
    { id: "in-progress", title: labels?.active ?? "In Progress", role: "active" },
    { id: "review", title: labels?.review ?? "Review", role: "review" },
    { id: "done", title: labels?.done ?? "Done", role: "done" },
  ];
}

export function createDefaultBoard(
  name = "Workspace",
  scope: BoardScope = { kind: "all" },
  columns?: KanbanColumn[],
): KanbanBoard {
  const now = new Date().toISOString();
  return {
    id: makeId("board"),
    name,
    scope,
    columns: columns && columns.length > 0 ? columns : defaultColumns(),
    cards: [],
    createdAt: now,
    updatedAt: now,
  };
}

export function createInitialState(): KanbanState {
  const board = createDefaultBoard();
  return { version: 1, activeBoardId: board.id, boards: [board] };
}

// ponytail: persisted in profile localStorage with Zod validation; move to sidecar JSON file if cross-profile sync is needed.
export function readKanbanState(): KanbanState {
  try {
    const raw = globalThis.localStorage?.getItem(KANBAN_STORAGE_KEY);
    if (!raw) return createInitialState();
    const parsed = KanbanStateSchema.safeParse(JSON.parse(raw));
    if (parsed.success && parsed.data.boards.length > 0) {
      const firstBoard = parsed.data.boards[0];
      if (!firstBoard) return createInitialState();
      const activeBoardId =
        parsed.data.activeBoardId &&
        parsed.data.boards.some((b) => b.id === parsed.data.activeBoardId)
          ? parsed.data.activeBoardId
          : firstBoard.id;
      return { version: 1, activeBoardId, boards: parsed.data.boards };
    }
  } catch {
    // Corrupted or unavailable storage falls back to a clean default board.
  }
  return createInitialState();
}

export function saveKanbanState(state: KanbanState): void {
  try {
    globalThis.localStorage?.setItem(KANBAN_STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Keep in-memory boards usable if storage quota is exceeded.
  }
}

export function boardProjects(board: KanbanBoard, projects: Project[]): Project[] {
  const scope = board.scope;
  if (scope.kind === "all") return projects;
  if (scope.kind === "project") {
    return projects.filter((p) => (p.path ?? "") === scope.path);
  }
  const set = new Set(scope.paths);
  return projects.filter((p) => p.path !== undefined && set.has(p.path));
}

export function defaultProjectPathForBoard(
  board: KanbanBoard,
  currentCwd: string | null,
  projects: Project[],
): string | null {
  if (board.scope.kind === "project") return board.scope.path || null;
  if (board.scope.kind === "projects") {
    if (currentCwd && board.scope.paths.includes(currentCwd)) return currentCwd;
    return board.scope.paths[0] ?? null;
  }
  if (currentCwd && projects.some((p) => p.path === currentCwd && p.projectRoot !== null)) {
    return currentCwd;
  }
  return null;
}

export function projectLabelForPath(path: string | null, projects: Project[]): string | null {
  if (!path) return null;
  const match = projects.find((p) => p.path === path || p.projectRoot === path);
  if (match) return match.name;
  let normalized = path.replaceAll("\\", "/");
  while (normalized.length > 1 && normalized.endsWith("/")) normalized = normalized.slice(0, -1);
  const parts = normalized.split("/");
  return parts[parts.length - 1] || path;
}

export function columnForRole(
  board: KanbanBoard,
  role: KanbanColumnRole,
): KanbanColumn | undefined {
  return board.columns.find((col) => col.role === role);
}

export function moveCardInList(
  cards: KanbanCard[],
  cardId: string,
  targetColumnId: string,
  beforeCardId?: string,
): KanbanCard[] {
  const card = cards.find((c) => c.id === cardId);
  if (!card) return cards;
  const updated: KanbanCard = {
    ...card,
    columnId: targetColumnId,
    updatedAt: new Date().toISOString(),
  };
  const rest = cards.filter((c) => c.id !== cardId);
  if (!beforeCardId || beforeCardId === cardId) return [...rest, updated];
  const insertAt = rest.findIndex((c) => c.id === beforeCardId);
  if (insertAt < 0) return [...rest, updated];
  return [...rest.slice(0, insertAt), updated, ...rest.slice(insertAt)];
}
