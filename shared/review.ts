import { z } from "zod";
import type { ReviewOverview, ReviewRun, ReviewRunRef, ReviewSuggestions } from "./review-run";

export const REVIEW_MODES = ["single", "panel", "swarm"] as const;
export const ReviewModeSchema = z.enum(REVIEW_MODES);
export type ReviewMode = z.infer<typeof ReviewModeSchema>;

export const REVIEW_SEVERITIES = ["critical", "high", "medium", "low"] as const;
export const ReviewSeveritySchema = z.enum(REVIEW_SEVERITIES);
export type ReviewSeverity = z.infer<typeof ReviewSeveritySchema>;

export const BUILTIN_LENSES = [
  "correctness",
  "security",
  "performance",
  "maintainability",
  "tests",
  "intent",
  "adversarial",
  "accessibility",
  "seo",
  "contracts",
] as const;
export type BuiltinLensId = (typeof BUILTIN_LENSES)[number];

export const REVIEW_MAX_LENSES = 12;
export const REVIEW_MAX_MODELS = 3;

export const ReviewLensSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("builtin"), id: z.enum(BUILTIN_LENSES) }),
  z.object({
    kind: z.literal("custom"),
    id: z.string().min(1).max(80),
    title: z.string().min(1).max(80),
    instructions: z.string().min(1).max(4000),
  }),
]);
export type ReviewLens = z.infer<typeof ReviewLensSchema>;

export const REVIEW_PRESETS = [
  "uncommitted",
  "last-commit",
  "unpushed",
  "branch",
  "since-release",
] as const;
export type ReviewPresetKind = (typeof REVIEW_PRESETS)[number];

/** What a review looks at: a change (a diff) or an area (files as they stand). */
export const ReviewTargetSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("uncommitted") }),
  z.object({ kind: z.literal("last-commit") }),
  z.object({ kind: z.literal("unpushed") }),
  z.object({ kind: z.literal("branch") }),
  z.object({ kind: z.literal("since-release") }),
  z.object({
    kind: z.literal("range"),
    from: z.string().min(1).max(200),
    to: z.string().min(1).max(200).optional(),
  }),
  z.object({
    kind: z.literal("paths"),
    paths: z.array(z.string().min(1).max(400)).min(1).max(60),
    title: z.string().max(120).optional(),
  }),
  z.object({
    kind: z.literal("session"),
    sessionId: z.string().min(1).max(200),
    title: z.string().max(160).optional(),
  }),
  /** A scope the user described in words. A read-only agent finds its files before review. */
  z.object({ kind: z.literal("brief"), text: z.string().min(1).max(2000) }),
  z.object({ kind: z.literal("project") }),
]);
export type ReviewTarget = z.infer<typeof ReviewTargetSchema>;

export const ReviewModelSchema = z.object({
  provider: z.string().min(1).max(120),
  model: z.string().min(1).max(200),
});
export type ReviewModel = z.infer<typeof ReviewModelSchema>;

export const ReviewStartInputSchema = z.object({
  target: ReviewTargetSchema,
  lenses: z.array(ReviewLensSchema).min(1).max(REVIEW_MAX_LENSES),
  mode: ReviewModeSchema,
  models: z.array(ReviewModelSchema).max(REVIEW_MAX_MODELS).optional(),
  note: z.string().max(4000).optional(),
  language: z.string().max(40).optional(),
});
export type ReviewStartInput = z.infer<typeof ReviewStartInputSchema>;

/** Run ids name files on disk, so only the characters `newId` produces are accepted. */
export function isReviewRunId(id: string): boolean {
  if (id.length < 4 || id.length > 80 || !id.startsWith("rv_")) return false;
  for (const char of id) {
    const plain =
      (char >= "a" && char <= "z") || (char >= "0" && char <= "9") || char === "_" || char === "-";
    if (!plain) return false;
  }
  return true;
}

export const ReviewRunRefInputSchema = z.object({ id: z.string().refine(isReviewRunId) });
export type ReviewRunRefInput = z.infer<typeof ReviewRunRefInputSchema>;

export const ReviewSuggestInputSchema = z.object({
  model: ReviewModelSchema.optional(),
  language: z.string().max(40).optional(),
});
export type ReviewSuggestInput = z.infer<typeof ReviewSuggestInputSchema>;

export const REVIEW_TRIAGE = ["open", "fixing", "wrong", "intended", "later"] as const;
export const ReviewTriageSchema = z.enum(REVIEW_TRIAGE);
export type ReviewTriage = z.infer<typeof ReviewTriageSchema>;

export const ReviewTriageInputSchema = z.object({
  id: z.string().refine(isReviewRunId),
  findingIds: z.array(z.string().min(1).max(40)).min(1).max(200),
  triage: ReviewTriageSchema,
});
export type ReviewTriageInput = z.infer<typeof ReviewTriageInputSchema>;

/** The `review` field of a response to any `review.*` command. */
export interface ReviewReply {
  overview?: ReviewOverview | undefined;
  suggestions?: ReviewSuggestions | undefined;
  run?: ReviewRun | undefined;
  runs?: ReviewRunRef[] | undefined;
  /** The prompt of the chat that fixes the findings marked as `fixing`. */
  handoff?: string | undefined;
}
