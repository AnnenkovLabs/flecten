import { z } from "zod";

// Contract of Atlas: the runtime that owns the files, the agent tool and the UI share it.

/** `project` is `<project>/.atlas/`, committed with the project; `personal` is `<profile>/atlas/`. */
export const LocalAtlasSpaceSchema = z.enum(["project", "personal"]);
/** `server` is the personal space of the linked server: it is never a folder on this computer. */
export const AtlasSpaceSchema = z.enum(["project", "personal", "server"]);
export const ATLAS_PROJECT_DIR = ".atlas";
export const ATLAS_PERSONAL_DIR = "atlas";

/** Paths are relative to the space root, POSIX separators, no `..`, no leading `/`. */
export const AtlasPathSchema = z.string().min(1).max(400);

export const AtlasKindSchema = z.enum(["page", "board", "canvas", "folder"]);
export const AtlasAuthorSchema = z.enum(["user", "agent"]);
export const AtlasPageTypeSchema = z.enum(["page", "spec", "plan", "milestone", "note"]);

export const AtlasIconSchema = z.string().max(16);

/** YAML frontmatter of a page. Unknown keys are kept as they are when a page is rewritten. */
export const AtlasFrontmatterSchema = z.looseObject({
  title: z.string().min(1).max(200),
  /** One emoji shown before the title. */
  icon: AtlasIconSchema.optional(),
  type: AtlasPageTypeSchema.default("page"),
  author: AtlasAuthorSchema.default("user"),
  created: z.string(),
  updated: z.string(),
  tags: z.array(z.string().max(60)).max(40).optional(),
  status: z.string().max(40).optional(),
  due: z.string().optional(),
  milestone: z.string().max(200).optional(),
  sources: z.array(z.string().max(400)).max(50).optional(),
  sessions: z.array(z.string().max(200)).max(200).optional(),
});

export const AtlasEntrySchema = z.object({
  path: AtlasPathSchema,
  kind: AtlasKindSchema,
  title: z.string(),
  icon: AtlasIconSchema.optional(),
  type: AtlasPageTypeSchema.optional(),
  author: AtlasAuthorSchema.optional(),
  updated: z.string().optional(),
  tags: z.array(z.string()).optional(),
  status: z.string().optional(),
  due: z.string().optional(),
  milestone: z.string().optional(),
  /** The first words of a page, without markup, for lists that preview it. */
  excerpt: z.string().optional(),
});

export const AtlasTreeSchema = z.object({
  space: AtlasSpaceSchema,
  root: z.string(),
  exists: z.boolean(),
  entries: z.array(AtlasEntrySchema),
});

export const AtlasDocumentSchema = z.object({
  space: AtlasSpaceSchema,
  path: AtlasPathSchema,
  text: z.string(),
  /** SHA-256 hex of `text`; writes must name the revision they replace. */
  revision: z.string(),
  backlinks: z.array(z.object({ path: AtlasPathSchema, title: z.string() })),
  /** Source files changed in git after the page's `updated`. */
  outdated: z.array(z.string()),
  proposals: z.number().int().nonnegative(),
});

/** Board on disk: `boards/<slug>/board.json` plus one `boards/<slug>/cards/<id>.md` per card. */
export const AtlasColumnSchema = z.object({
  id: z.string().min(1).max(60),
  title: z.string().min(1).max(60),
  role: z.enum(["backlog", "active", "review", "done", "custom"]).default("custom"),
});

export const AtlasBoardMetaSchema = z.object({
  id: z.string().min(1).max(80),
  name: z.string().min(1).max(80),
  icon: AtlasIconSchema.optional(),
  columns: z.array(AtlasColumnSchema).min(1).max(20),
  createdAt: z.string(),
  updatedAt: z.string(),
  /** Of `board.json` as read; a save that sends it replaces only that version. */
  revision: z.string().optional(),
});

/** Card frontmatter; the Markdown body is `description`. */
export const AtlasCardSchema = z.object({
  id: z.string().min(1).max(80),
  title: z.string().min(1).max(160),
  status: z.string().min(1).max(60),
  description: z.string().max(20000).default(""),
  priority: z.enum(["low", "normal", "high"]).default("normal"),
  projectPath: z.string().nullable().default(null),
  sessionId: z.string().nullable().default(null),
  milestone: z.string().max(200).optional(),
  provider: z.string().nullable().default(null),
  model: z.string().nullable().default(null),
  reasoning: z.string().nullable().default(null),
  variant: z.string().nullable().default(null),
  attachments: z.array(z.string()).default([]),
  /** Composer mention spans of the description, kept as the kanban stored them. */
  mentions: z.array(z.record(z.string(), z.unknown())).default([]),
  author: AtlasAuthorSchema.default("user"),
  /** The pull request linked to this card; merged moves the card to done. */
  pullRequest: z
    .object({
      repo: z.string(),
      number: z.number().int(),
      url: z.string(),
      state: z.enum(["open", "merged", "closed"]),
    })
    .optional(),
  createdAt: z.string(),
  updatedAt: z.string(),
  revision: z.string().optional(),
});

export const AtlasBoardSchema = AtlasBoardMetaSchema.extend({
  space: AtlasSpaceSchema,
  path: AtlasPathSchema,
  cards: z.array(AtlasCardSchema),
  /** Card files that could not be read. */
  damaged: z.array(z.string()).optional(),
});

/** JSON Canvas 1.0 (jsoncanvas.org), stored as `*.canvas`. */
const CanvasColor = z.string().max(16).optional();
const CanvasNodeBase = z.looseObject({
  id: z.string().min(1),
  x: z.number(),
  y: z.number(),
  width: z.number(),
  height: z.number(),
  color: CanvasColor,
});
export const AtlasCanvasSchema = z.looseObject({
  nodes: z
    .array(
      z.discriminatedUnion("type", [
        CanvasNodeBase.extend({ type: z.literal("text"), text: z.string() }),
        CanvasNodeBase.extend({
          type: z.literal("file"),
          file: z.string(),
          subpath: z.string().optional(),
        }),
        CanvasNodeBase.extend({ type: z.literal("link"), url: z.string() }),
        CanvasNodeBase.extend({
          type: z.literal("group"),
          label: z.string().optional(),
          background: z.string().optional(),
        }),
      ]),
    )
    .default([]),
  edges: z
    .array(
      z.looseObject({
        id: z.string().min(1),
        fromNode: z.string(),
        toNode: z.string(),
        fromSide: z.enum(["top", "right", "bottom", "left"]).optional(),
        toSide: z.enum(["top", "right", "bottom", "left"]).optional(),
        fromEnd: z.enum(["none", "arrow"]).optional(),
        toEnd: z.enum(["none", "arrow"]).optional(),
        color: CanvasColor,
        label: z.string().optional(),
      }),
    )
    .default([]),
});

/** An agent's change to a page whose author is the user waits here until the user decides. */
export const AtlasProposalSchema = z.object({
  id: z.string(),
  space: AtlasSpaceSchema,
  path: AtlasPathSchema,
  sessionId: z.string().nullable(),
  summary: z.string().max(400),
  baseRevision: z.string().nullable(),
  base: z.string(),
  text: z.string(),
  createdAt: z.string(),
});

/** A deleted page, board, canvas, folder or card that can still be restored. */
export const AtlasTrashItemSchema = z.object({
  id: z.string(),
  path: AtlasPathSchema,
  kind: z.enum([...AtlasKindSchema.options, "card"]),
  title: z.string(),
  deletedAt: z.string(),
});

export const AtlasSearchHitSchema = z.object({
  space: AtlasSpaceSchema,
  path: AtlasPathSchema,
  title: z.string(),
  line: z.number().int().nonnegative(),
  excerpt: z.string(),
});

/** One chat or sandbox of this project that was left before it finished. */
export const AtlasUnfinishedSchema = z.object({
  sessionId: z.string(),
  title: z.string(),
  state: z.enum(["interrupted", "running", "waiting", "stopped", "unapplied"]),
  /** One line: where the work stopped and what is next. */
  where: z.string().max(300),
  updatedAt: z.string(),
  sandboxId: z.string().optional(),
});

export const AtlasChangedSchema = z.object({
  type: z.literal("atlas.changed"),
  space: AtlasSpaceSchema,
  paths: z.array(AtlasPathSchema),
});

export type AtlasSpace = z.infer<typeof AtlasSpaceSchema>;
export type LocalAtlasSpace = z.infer<typeof LocalAtlasSpaceSchema>;
export type AtlasKind = z.infer<typeof AtlasKindSchema>;
export type AtlasFrontmatter = z.infer<typeof AtlasFrontmatterSchema>;
export type AtlasEntry = z.infer<typeof AtlasEntrySchema>;
export type AtlasTree = z.infer<typeof AtlasTreeSchema>;
export type AtlasDocument = z.infer<typeof AtlasDocumentSchema>;
export type AtlasColumn = z.infer<typeof AtlasColumnSchema>;
export type AtlasBoardMeta = z.infer<typeof AtlasBoardMetaSchema>;
export type AtlasCard = z.infer<typeof AtlasCardSchema>;
export type AtlasBoard = z.infer<typeof AtlasBoardSchema>;
export type AtlasCanvas = z.infer<typeof AtlasCanvasSchema>;
export type AtlasProposal = z.infer<typeof AtlasProposalSchema>;
export type AtlasTrashItem = z.infer<typeof AtlasTrashItemSchema>;
export type AtlasSearchHit = z.infer<typeof AtlasSearchHitSchema>;
export type AtlasUnfinished = z.infer<typeof AtlasUnfinishedSchema>;
