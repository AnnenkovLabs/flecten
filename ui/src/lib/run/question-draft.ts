import { z } from "zod";
import type { QuestionAnswer, QuestionItem } from "../../../../shared/question";

export interface QuestionDraft {
  selected: Record<string, string[]>;
  custom: Record<string, string>;
}

const savedSchema = z.object({
  step: z.number().int().nonnegative(),
  draft: z.object({
    selected: z.record(z.string(), z.array(z.string())),
    custom: z.record(z.string(), z.string()),
  }),
});
const PREFIX = "flecten.question-draft.v1:";

/** An answer not sent yet: it outlives a change of chat and a reload of the window. */
export function saveQuestionDraft(key: string, step: number, draft: QuestionDraft): void {
  try {
    globalThis.sessionStorage?.setItem(PREFIX + key, JSON.stringify({ step, draft }));
  } catch {}
}

export function savedQuestionDraft(
  key: string,
): { step: number; draft: QuestionDraft } | undefined {
  try {
    const raw = globalThis.sessionStorage?.getItem(PREFIX + key);
    return raw ? savedSchema.parse(JSON.parse(raw)) : undefined;
  } catch {
    return undefined;
  }
}

export function isQuestionAnswered(draft: QuestionDraft, id: string): boolean {
  return (draft.selected[id]?.length ?? 0) > 0 || (draft.custom[id]?.trim().length ?? 0) > 0;
}

export function canSubmitQuestionDraft(
  draft: QuestionDraft,
  questions: readonly QuestionItem[],
): boolean {
  return questions.some((question) => isQuestionAnswered(draft, question.id));
}

export function toggleQuestionOption(
  draft: QuestionDraft,
  question: QuestionItem,
  label: string,
): QuestionDraft {
  const prev = draft.selected[question.id] ?? [];
  if (question.multiple) {
    const next = prev.includes(label) ? prev.filter((item) => item !== label) : [...prev, label];
    return { selected: { ...draft.selected, [question.id]: next }, custom: draft.custom };
  }
  const next = prev.includes(label) ? [] : [label];
  return { selected: { ...draft.selected, [question.id]: next }, custom: draft.custom };
}

export function setQuestionCustomText(
  draft: QuestionDraft,
  question: QuestionItem,
  value: string,
): QuestionDraft {
  return { selected: draft.selected, custom: { ...draft.custom, [question.id]: value } };
}

export function buildQuestionAnswers(
  draft: QuestionDraft,
  questions: readonly QuestionItem[],
): QuestionAnswer[] {
  return questions.map((question) => {
    const values = [...(draft.selected[question.id] ?? [])];
    const text = (draft.custom[question.id] ?? "").trim();
    return {
      id: question.id,
      values,
      ...(text.length > 0 ? { customText: text } : {}),
    };
  });
}
