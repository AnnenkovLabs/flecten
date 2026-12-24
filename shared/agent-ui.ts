import { z } from "zod";

/** What an agent can do in the open Flecten window. The renderer runs it and answers with its state. */
export const AGENT_UI_PANES = [
  "changes",
  "file",
  "terminal",
  "ide",
  "review",
  "twin",
  "atlas",
  "kanban",
  "pull",
  "history",
  "subagent",
  "browser",
] as const;
export type AgentUiPane = (typeof AGENT_UI_PANES)[number];

/** Settings pages; the window checks this list against the pages it really draws. */
export const AGENT_UI_SETTINGS_PAGES = [
  "general",
  "appearance",
  "themes",
  "remote",
  "computers",
  "server",
  "models",
  "providers",
  "permissions",
  "tools",
  "schedule",
  "dictionary",
  "browser",
  "mcp",
  "hooks",
  "skills",
  "modules",
  "about",
] as const;

export const AgentUiActionSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("layout") }),
  z.object({
    kind: z.literal("pane.open"),
    pane: z.enum(AGENT_UI_PANES),
    path: z.string().optional(),
    line: z.number().int().positive().optional(),
    id: z.string().optional(),
  }),
  z.object({ kind: z.literal("pane.close") }),
  z.object({ kind: z.literal("sidebar"), open: z.boolean() }),
  z.object({
    kind: z.literal("chat.open"),
    sessionId: z.string(),
    place: z.enum(["main", "split"]),
  }),
  z.object({
    kind: z.literal("settings.open"),
    page: z.enum(AGENT_UI_SETTINGS_PAGES).optional(),
  }),
  z.object({ kind: z.literal("appearance.read") }),
  z.object({
    kind: z.literal("appearance.change"),
    theme: z.string().optional(),
    language: z.string().optional(),
    scale: z.number().optional(),
  }),
  z.object({ kind: z.literal("notify"), title: z.string(), message: z.string() }),
  z.object({ kind: z.literal("draft"), text: z.string() }),
  z.object({ kind: z.literal("reveal"), path: z.string() }),
  z.object({
    kind: z.literal("editor"),
    path: z.string(),
    line: z.number().int().positive().optional(),
  }),
]);
export type AgentUiAction = z.infer<typeof AgentUiActionSchema>;

/** Server to window. Every window of the workspace gets it, the first answer counts. */
export const AgentUiEventSchema = z.object({
  type: z.literal("agent.ui"),
  id: z.string(),
  sessionId: z.string(),
  /** A window that receives a replayed, old action leaves it alone. */
  sentAt: z.number(),
  action: AgentUiActionSchema,
});
export type AgentUiEvent = z.infer<typeof AgentUiEventSchema>;

/** Window to server, sent as the `agent.ui.result` command. */
export const AgentUiResultSchema = z.object({
  id: z.string(),
  ok: z.boolean(),
  data: z.record(z.string(), z.unknown()).optional(),
  error: z.string().optional(),
});
export type AgentUiResult = z.infer<typeof AgentUiResultSchema>;
