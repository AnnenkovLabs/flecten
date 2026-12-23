import { z } from "zod";
import { PlanAnswerSchema, PlanDocumentSchema } from "./plan";

export const QuestionOptionSchema = z
  .object({
    label: z.string().trim().min(1).max(160),
    description: z.string().trim().max(400).optional(),
  })
  .strict();
export type QuestionOption = z.infer<typeof QuestionOptionSchema>;

export const QuestionItemSchema = z
  .object({
    id: z.string().trim().min(1).max(64),
    header: z.string().trim().min(1).max(40),
    question: z.string().trim().min(1).max(1000),
    options: z.array(QuestionOptionSchema).max(10),
    multiple: z.boolean().optional(),
    allowCustom: z.boolean().optional(),
    /** A plan waiting for approval: the interface shows its own two choices. */
    kind: z.literal("plan").optional(),
    plan: PlanDocumentSchema.optional(),
  })
  .strict();
export type QuestionItem = z.infer<typeof QuestionItemSchema>;

export const PendingQuestionSchema = z
  .object({
    id: z.string().min(1),
    callId: z.string().optional(),
    actor: z.string().optional(),
    background: z.boolean().optional(),
    questions: z.array(QuestionItemSchema).min(1).max(6),
    createdAt: z.number(),
  })
  .strict();
export type PendingQuestion = z.infer<typeof PendingQuestionSchema>;

export const QuestionAnswerSchema = z
  .object({
    id: z.string().trim().min(1).max(64),
    values: z.array(z.string().max(4000)).max(20),
    customText: z.string().max(4000).optional(),
    plan: PlanAnswerSchema.optional(),
  })
  .strict();
export type QuestionAnswer = z.infer<typeof QuestionAnswerSchema>;

export const QuestionResolutionSchema = z
  .object({
    id: z.string().min(1),
    status: z.enum(["answered", "dismissed", "aborted"]),
    answers: z.array(QuestionAnswerSchema),
    note: z.string().max(4000).optional(),
  })
  .strict();
export type QuestionResolution = z.infer<typeof QuestionResolutionSchema>;

export interface QuestionPrompt {
  id: string;
  callId?: string | undefined;
  actor?: string | undefined;
  background?: boolean | undefined;
  questions: QuestionItem[];
}

export interface QuestionGate {
  ask(prompt: QuestionPrompt, signal: AbortSignal): Promise<QuestionResolution>;
  askBackground?(prompt: QuestionPrompt): PendingQuestion;
}

const RECOMMENDED_SUFFIX = " (recommended)";

export function parseRecommendedLabel(label: string): { text: string; recommended: boolean } {
  const lower = label.toLowerCase();
  if (lower.endsWith(RECOMMENDED_SUFFIX) && label.length > RECOMMENDED_SUFFIX.length) {
    return {
      text: label.slice(0, label.length - RECOMMENDED_SUFFIX.length).trim(),
      recommended: true,
    };
  }
  return { text: label, recommended: false };
}

function formatSingleAnswer(answer: QuestionAnswer | undefined): string {
  if (!answer) return "(no answer)";
  const parts: string[] = [];
  for (const value of answer.values) {
    const clean = parseRecommendedLabel(value).text.trim();
    if (clean.length > 0) parts.push(clean);
  }
  if (answer.customText && answer.customText.trim().length > 0) {
    const custom = answer.customText.trim();
    if (!parts.includes(custom)) parts.push(custom);
  }
  return parts.length > 0 ? parts.join(", ") : "(no answer)";
}

export function formatQuestionAnswers(
  questions: readonly QuestionItem[],
  answers: readonly QuestionAnswer[],
  note?: string,
  heading = "User answered:",
): string {
  const byId = new Map(answers.map((answer) => [answer.id, answer]));
  const lines = [heading];
  for (const item of questions) {
    lines.push(`- ${item.header} (${item.question}): ${formatSingleAnswer(byId.get(item.id))}`);
  }
  if (note && note.trim().length > 0) {
    lines.push(`Note: ${note.trim()}`);
  }
  return lines.join("\n");
}

export function formatQuestionDismissal(questions: readonly QuestionItem[], note?: string): string {
  const headers = questions.map((item) => item.header).join(", ");
  const trimmed = note?.trim();
  const base = headers
    ? `User dismissed the background question (${headers}) without answering.`
    : "User dismissed the background question without answering.";
  return trimmed ? `${base} Note: ${trimmed}` : `${base} Proceed with sensible defaults.`;
}

export type QuestionEvent =
  | { type: "question.requested"; sessionId: string; question: PendingQuestion }
  | { type: "question.resolved"; sessionId: string; resolution: QuestionResolution };

export type QuestionCommand =
  | {
      type: "question.respond";
      requestId: string;
      sessionId?: string;
      id: string;
      answers: QuestionAnswer[];
      note?: string;
    }
  | {
      type: "question.dismiss";
      requestId: string;
      sessionId?: string;
      id: string;
      note?: string;
    };
