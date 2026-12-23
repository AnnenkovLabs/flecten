import { z } from "zod";
import { ModelChoiceSchema } from "./model-choice";

/** A skill whose verbatim text the harness added to the conversation. */
export const SkillReferenceSchema = z
  .object({
    name: z.string().min(1).max(256),
    revision: z.string().min(1).max(128),
    directory: z.string().max(4096),
    resources: z.array(z.string().max(4096)).max(1000),
    trust: z.enum(["trusted", "untrusted"]),
    version: z.string().max(64).optional(),
  })
  .strict();
export type SkillReference = z.infer<typeof SkillReferenceSchema>;
export const SkillReferencesSchema = z.array(SkillReferenceSchema).max(200);

const line = (max: number) => z.string().trim().min(1).max(max);

/** Metadata about a skill. It never replaces or paraphrases the skill's own text. */
export const SkillCardSchema = z.object({
  situations: z.array(line(500)).min(1).max(16),
  changes: line(1000),
  notFor: z.array(line(500)).max(12),
  closest: z.array(z.object({ skill: line(256), difference: line(700) })).max(6),
  /** One short line the agent sees in place of the description; older cards have none. */
  when: line(160).optional(),
});
export type SkillCard = z.infer<typeof SkillCardSchema>;

export const SkillCardsSnapshotSchema = z.object({
  /** Whether background selection is on. */
  enabled: z.boolean(),
  state: z.enum(["idle", "writing", "cancelled", "error"]),
  /** Skills whose current text has a complete card. */
  ready: z.array(z.object({ name: z.string(), card: SkillCardSchema })),
  /** Installed, trusted skills without a complete card for their current text. */
  missing: z.array(z.string()),
  /** Progress of the current or last writing job. */
  progress: z.object({ total: z.number(), done: z.number() }),
  failed: z.array(z.object({ name: z.string(), message: z.string() })),
  model: ModelChoiceSchema.optional(),
  usage: z.object({
    input: z.number(),
    output: z.number(),
    cached: z.number(),
    costUsd: z.number().optional(),
  }),
});
export type SkillCardsSnapshot = z.infer<typeof SkillCardsSnapshotSchema>;
