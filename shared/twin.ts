import { z } from "zod";
import { ModelChoiceSchema } from "./model-choice";

export const TwinSourceIdSchema = z.preprocess(
  (value) => (value === "liquid" ? "flecten" : value),
  z.enum([
    "claude",
    "codex",
    "cursor",
    "omp",
    "kilo",
    "deepseek",
    "opencode",
    "hermes",
    "commandcode",
    "flecten",
  ]),
);
export type TwinSourceId = z.infer<typeof TwinSourceIdSchema>;
const text = (max: number) => z.string().min(1).max(max);
/** `calm` marks an ordinary edit or request: most taste shows without any emotion. */
export const TwinReactionSchema = z.enum(["anger", "calm", "like", "delight"]);
/**
 * `case`: one thing that happened, with no conclusion drawn from it.
 * `pattern`: the same thing repeated in different sessions; `basis` names those cases.
 * `rule`: the user said it holds always or never, in their own words.
 * `hint`: an older summary without the work behind it. Weakest evidence.
 */
export const TwinLayerSchema = z.enum(["case", "pattern", "rule", "hint"]);
export type TwinLayer = z.infer<typeof TwinLayerSchema>;
const areaName = z
  .string()
  .transform((value) => value.trim().toLowerCase())
  .pipe(z.string().min(1).max(60));
/** Kind of work a case belongs to. An absent area applies everywhere. */
export const TwinAreaSchema = z.object({ type: areaName, subtype: areaName.optional() }).strict();
export type TwinArea = z.infer<typeof TwinAreaSchema>;
export const TWIN_AREA_LIMITS = { types: 3, subtypes: 4 } as const;
export const TwinAreasSchema = z
  .array(TwinAreaSchema)
  .max(TWIN_AREA_LIMITS.types + TWIN_AREA_LIMITS.subtypes)
  .refine(
    (areas) =>
      new Set(areas.map((area) => area.type)).size <= TWIN_AREA_LIMITS.types &&
      new Set(areas.flatMap((area) => (area.subtype ? [`${area.type}/${area.subtype}`] : [])))
        .size <= TWIN_AREA_LIMITS.subtypes,
    "One session uses at most 3 types and 4 subtypes",
  );
export const TwinEmotionSchema = z.enum(["calm", "pleased", "angry", "furious"]);
export const TwinEvidenceSchema = z
  .object({
    sourceId: TwinSourceIdSchema,
    sessionId: text(256),
    reference: text(1024),
    quote: text(4000),
    digest: text(64),
    precedingAssistant: z.string().max(4000).optional(),
    /** When the words were said, in epoch milliseconds. */
    saidAt: z.number().int().optional(),
  })
  .strict();
export const TwinCandidateSchema = z
  .object({
    id: text(100),
    kind: z.enum(["preference", "lesson", "decision"]).default("lesson"),
    layer: TwinLayerSchema.default("hint"),
    area: TwinAreaSchema.optional(),
    /** What the agent had done when the user reacted, and what it became afterwards. */
    before: z.string().max(2000).default(""),
    after: z.string().max(2000).default(""),
    basis: z.array(text(100)).max(12).default([]),
    reaction: TwinReactionSchema.default("like"),
    strength: z.number().int().min(1).max(3).default(2),
    voice: z.string().max(600).default(""),
    summary: text(300),
    content: text(2000),
    appliesWhen: text(300),
    evidence: z.array(TwinEvidenceSchema).min(1).max(4),
  })
  .strict();
export type TwinCandidate = z.infer<typeof TwinCandidateSchema>;
export const TwinEntrySchema = TwinCandidateSchema.extend({
  revision: z.number().int().min(1),
  updatedAt: text(64),
});
export const TwinSourceSchema = z.object({
  id: TwinSourceIdSchema,
  name: text(100),
  path: text(1024),
  available: z.boolean(),
  sessions: z.number().int().min(0),
  selected: z.boolean(),
  status: z.enum(["not-scanned", "ready", "missing", "unsupported", "limited", "error"]),
  warnings: z.array(text(1000)),
});
export type TwinSource = z.infer<typeof TwinSourceSchema>;
export const TwinUsageSchema = z.object({
  input: z.number().min(0),
  output: z.number().min(0),
  cached: z.number().min(0),
  costUsd: z.number().min(0).optional(),
  requested: z.literal(false).optional(),
  charges: z
    .array(
      z.object({
        input: z.number().nonnegative(),
        output: z.number().nonnegative(),
        cached: z.number().nonnegative(),
        costUsd: z.number().nonnegative().optional(),
      }),
    )
    .optional(),
  missingRequests: z.number().int().nonnegative().optional(),
});
export const TwinTraceStepSchema = z
  .object({
    id: text(100),
    kind: z.enum(["batch", "tool", "reasoning"]),
    label: text(300),
    detail: z.string().max(500).optional(),
    status: z.enum(["running", "done", "error"]).default("done"),
  })
  .strict();
export type TwinTraceStep = z.infer<typeof TwinTraceStepSchema>;
export const TwinSnapshotSchema = z.object({
  enabled: z.boolean(),
  trainingModel: ModelChoiceSchema.optional(),
  sources: z.array(TwinSourceSchema),
  candidates: z.array(TwinCandidateSchema),
  entries: z.array(TwinEntrySchema),
  training: z.object({
    state: z.enum(["idle", "reading", "learning", "ready", "cancelled", "error"]),
    message: z.string().max(2000),
    sessions: z.number().int().min(0),
    messages: z.number().int().min(0),
    usage: TwinUsageSchema,
    provider: z.string(),
    model: z.string(),
    samples: z
      .array(
        z
          .object({
            sourceId: TwinSourceIdSchema,
            sessionId: text(256),
            quote: text(4000),
          })
          .strict(),
      )
      .max(16)
      .optional(),
    trace: z.array(TwinTraceStepSchema).max(40).optional(),
  }),
  limits: z.object({
    maxCandidates: z.number().int(),
    maxProfileEntries: z.number().int(),
  }),
});
export type TwinSnapshot = z.infer<typeof TwinSnapshotSchema>;
export const TwinTrainSchema = z.object({
  sourceIds: z.array(TwinSourceIdSchema).min(1).max(12),
  trainingModel: ModelChoiceSchema.optional(),
});
export const TwinConfigureSchema = z.object({
  enabled: z.boolean().optional(),
  sourceIds: z.array(TwinSourceIdSchema).max(12).optional(),
  trainingModel: ModelChoiceSchema.nullable().optional(),
});
export const TwinReviewSchema = z.object({
  candidateId: text(100),
  action: z.enum(["accept", "reject"]),
  edits: z
    .object({
      summary: text(300),
      content: text(2000),
      appliesWhen: text(300),
      reaction: TwinReactionSchema.optional(),
      strength: z.number().int().min(1).max(3).optional(),
      voice: text(600).optional(),
    })
    .optional(),
});
export const TwinForgetSchema = z.object({
  id: text(256),
  expectedRevision: z.number().int().min(1),
});
export const TwinTeachSchema = z.object({
  summary: text(300),
  content: text(2000),
  appliesWhen: text(300),
  path: text(1024).optional(),
  before: z.string().max(2000).optional(),
  after: z.string().max(2000).optional(),
  reaction: TwinReactionSchema.optional(),
  strength: z.number().int().min(1).max(3).optional(),
  voice: z.string().max(600).optional(),
});
export type TwinTeach = z.infer<typeof TwinTeachSchema>;

export const TwinDelegateInputSchema = z
  .object({
    phase: z.enum(["prepare", "checkpoint", "final", "question"]),
    userMessages: z.array(z.string().max(16000)).max(16),
    task: z.string().max(16000),
    directive: z.string().max(16000),
    /** The reply exactly as it stands in the chat. Everything else is read from the trajectory. */
    result: z.string().max(24000).optional(),
    /** Chat whose trajectory Twin follows; without it Twin judges the request alone. */
    chatId: text(256).optional(),
    /** Start of the stretch Twin has not looked at yet. */
    since: text(64).optional(),
    areas: TwinAreasSchema.optional(),
  })
  .strict();
export type TwinDelegateInput = z.infer<typeof TwinDelegateInputSchema>;
export const TwinDecisionSchema = z
  .object({
    verdict: z.enum(["pass", "revise", "ask_user"]),
    voice: z.string().max(3000),
    instructions: z.string().max(6000),
    entryIds: z.array(text(256)).max(8),
    emotion: TwinEmotionSchema,
    areas: TwinAreasSchema.default([]),
    /** How many more steps of work to let pass before looking again. */
    lookAgainAfter: z.number().int().min(1).max(60).optional(),
    usage: TwinUsageSchema,
    provider: z.string(),
    model: z.string(),
  })
  .strict();
export type TwinDecision = z.infer<typeof TwinDecisionSchema>;
/** One stretch of work with the user's words about it: what was done, what was said, what changed. */
export const TwinEpisodeSchema = z
  .object({
    sessionId: text(256),
    text: z.string().min(1).max(16000),
    before: z.string().max(4000).optional(),
    after: z.string().max(4000).optional(),
    precedingAssistant: z.string().max(16000).optional(),
    reference: text(1024).optional(),
  })
  .strict();
export type TwinEpisode = z.infer<typeof TwinEpisodeSchema>;
export const TwinUpdateSchema = z.object({
  id: text(256),
  expectedRevision: z.number().int().min(1),
  edits: z
    .object({
      summary: text(300),
      content: text(2000),
      appliesWhen: text(300),
      reaction: TwinReactionSchema,
      strength: z.number().int().min(1).max(3),
      voice: z.string().max(600),
    })
    .strict(),
});
