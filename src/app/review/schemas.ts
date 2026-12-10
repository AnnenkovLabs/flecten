import { z } from "zod";
import { REVIEW_SEVERITIES } from "../../../shared/review";

export const ReviewerCandidateSchema = z.object({
  title: z.string(),
  severity: z.enum(REVIEW_SEVERITIES),
  confidence: z.number(),
  file: z.string(),
  startLine: z.number(),
  endLine: z.number().optional(),
  evidence: z.string(),
  body: z.string(),
  suggestion: z.string().optional(),
  preExisting: z.boolean().optional(),
  lens: z.string().optional(),
});

export const ReviewerOutputSchema = z.object({
  findings: z.array(ReviewerCandidateSchema).default([]),
  reviewed: z.array(z.string()).default([]),
  skipped: z.array(z.object({ path: z.string(), reason: z.string() })).default([]),
  notes: z.string().optional(),
});
export type ReviewerOutput = z.infer<typeof ReviewerOutputSchema>;

export const VerifierDecisionSchema = z.object({
  id: z.string(),
  decision: z.enum(["confirmed", "refuted", "unresolved", "duplicate"]),
  reason: z.string(),
  duplicateOf: z.string().optional(),
  severity: z.enum(REVIEW_SEVERITIES).optional(),
  evidence: z
    .object({
      file: z.string(),
      startLine: z.number(),
      endLine: z.number(),
      quote: z.string(),
    })
    .optional(),
});

export const VerifierOutputSchema = z.object({
  decisions: z.array(VerifierDecisionSchema).default([]),
});
export type VerifierOutput = z.infer<typeof VerifierOutputSchema>;

export const JudgeOutputSchema = z.object({
  summary: z.string(),
});
export type JudgeOutput = z.infer<typeof JudgeOutputSchema>;

export const SuggestOutputSchema = z.object({
  areas: z
    .array(
      z.object({
        title: z.string(),
        paths: z.array(z.string()),
        reason: z.string(),
      }),
    )
    .default([]),
  lenses: z.array(z.object({ title: z.string(), instructions: z.string() })).default([]),
  sessions: z
    .array(
      z.object({
        sessionId: z.string(),
        title: z.string(),
        verify: z.string(),
      }),
    )
    .default([]),
});
export type SuggestOutput = z.infer<typeof SuggestOutputSchema>;
