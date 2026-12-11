import { z } from "zod";
import { REVIEW_SEVERITIES, type ReviewSeverity } from "../../../shared/review";

/*
 * What review agents return. The child runner validates a report against these schemas and
 * asks the model to repair it once, so they accept what models commonly send (null for an
 * absent field, a near-miss severity word) and the engine normalizes the values afterwards.
 */

export const ReviewerCandidateSchema = z.object({
  title: z.string(),
  severity: z.string().describe("critical, high, medium or low"),
  confidence: z.number().describe("100, 75, 50 or 25"),
  file: z.string(),
  startLine: z.number(),
  endLine: z.number().nullish(),
  evidence: z.string(),
  body: z.string(),
  suggestion: z.string().nullish(),
  preExisting: z.boolean().nullish(),
  lens: z.string().nullish().describe("the lens this finding belongs to"),
});

export const ReviewerOutputSchema = z.object({
  findings: z.array(ReviewerCandidateSchema).default([]),
  reviewed: z.array(z.string()).default([]),
  skipped: z.array(z.object({ file: z.string(), reason: z.string().nullish() })).default([]),
  notes: z.string().nullish(),
});
export type ReviewerOutput = z.infer<typeof ReviewerOutputSchema>;

export const VerifierDecisionSchema = z.object({
  id: z.string(),
  decision: z.string().describe("confirmed, refuted, unresolved or duplicate"),
  reason: z.string(),
  duplicateOf: z.string().nullish(),
  severity: z.string().nullish(),
  evidence: z
    .object({
      file: z.string(),
      startLine: z.number(),
      endLine: z.number().nullish(),
      quote: z.string(),
    })
    .nullish(),
});
export type VerifierDecision = z.infer<typeof VerifierDecisionSchema>;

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
        reason: z.string().nullish(),
      }),
    )
    .default([]),
  lenses: z.array(z.object({ title: z.string(), instructions: z.string() })).default([]),
  sessions: z
    .array(
      z.object({
        sessionId: z.string(),
        title: z.string().nullish(),
        files: z.array(z.string()).nullish(),
        verify: z.string().nullish(),
      }),
    )
    .default([]),
});
export type SuggestOutput = z.infer<typeof SuggestOutputSchema>;

/** The paths that hold a scope the user described in words. */
export const BriefOutputSchema = z.object({
  paths: z.array(z.string()).default([]).describe("paths or globs that exist in the project"),
});

const SEVERITY_WORDS: Record<string, ReviewSeverity> = {
  blocker: "critical",
  severe: "critical",
  major: "high",
  important: "high",
  moderate: "medium",
  minor: "low",
  trivial: "low",
  info: "low",
  nit: "low",
};

/** Reads the severity word a model sent. An unknown word lands on `medium`. */
export function toSeverity(value: string | null | undefined): ReviewSeverity {
  const word = (value ?? "").trim().toLowerCase();
  return REVIEW_SEVERITIES.find((item) => item === word) ?? SEVERITY_WORDS[word] ?? "medium";
}

export type VerifierVerdict = "confirmed" | "refuted" | "unresolved" | "duplicate";
const VERDICTS: readonly VerifierVerdict[] = ["confirmed", "refuted", "unresolved", "duplicate"];

/** Reads a verifier decision. Anything unexpected leaves the candidate unresolved. */
export function toVerdict(value: string): VerifierVerdict {
  const word = value.trim().toLowerCase();
  return VERDICTS.find((item) => item === word) ?? "unresolved";
}
