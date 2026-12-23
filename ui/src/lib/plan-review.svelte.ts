// The review of a waiting plan: what the user has written on it, and how it is answered.
import { z } from "zod";
import { PLAN_CHANGE, PLAN_START, type PlanAnswer, PlanCommentSchema } from "../../../shared/plan";
import { answerQuestion } from "./run/intents";
import type { PendingQuestionItem } from "./run/questions.svelte";

const DraftSchema = z.object({
  /** `block` is the source of the passage a comment sits under. */
  comments: z.array(PlanCommentSchema.extend({ id: z.string(), block: z.string() })),
  /** The plan as the user edited it. */
  text: z.string().optional(),
});
export type PlanDraft = z.infer<typeof DraftSchema>;
export type DraftComment = PlanDraft["comments"][number];

const key = (callId: string) => `flecten.plan-review.${callId}`;
export const callOf = (item: PendingQuestionItem) => item.question.callId ?? item.id;
export const isPlanQuestion = (item: PendingQuestionItem) =>
  item.question.questions[0]?.kind === "plan";

function stored(callId: string): PlanDraft {
  try {
    return DraftSchema.parse(JSON.parse(localStorage.getItem(key(callId)) ?? "null"));
  } catch {
    return { comments: [] };
  }
}

class PlanReview {
  /** Plans that wait for the user, as the docks on screen report them. */
  waiting = $state.raw<PendingQuestionItem[]>([]);
  #drafts = $state<Record<string, PlanDraft>>({});

  draft(callId: string): PlanDraft {
    return this.#drafts[callId] ?? stored(callId);
  }

  /** Kept in the window's storage, so a reload loses nothing while the plan waits. */
  save(callId: string, draft: PlanDraft): void {
    this.#drafts[callId] = draft;
    if (draft.comments.length === 0 && draft.text === undefined)
      localStorage.removeItem(key(callId));
    else localStorage.setItem(key(callId), JSON.stringify(draft));
  }

  forget(callId: string): void {
    delete this.#drafts[callId];
    localStorage.removeItem(key(callId));
  }

  show(item: PendingQuestionItem): () => void {
    this.waiting = [...this.waiting.filter((each) => each.id !== item.id), item];
    return () => {
      this.waiting = this.waiting.filter((each) => each !== item);
    };
  }

  waitingIn(sessionId: string | undefined): boolean {
    return this.waiting.some((item) => item.sessionId === sessionId);
  }

  answer(item: PendingQuestionItem, choice: Pick<PlanAnswer, "start" | "chatId" | "note">): void {
    const { comments, text } = this.draft(callOf(item));
    const plan: PlanAnswer = {
      ...choice,
      ...(text === undefined ? {} : { text }),
      ...(comments.length > 0
        ? { comments: comments.map(({ quote, section, comment }) => ({ quote, section, comment })) }
        : {}),
    };
    answerQuestion(item.sessionId, item.id, [
      { id: "plan", values: [choice.start ? PLAN_START : PLAN_CHANGE], plan },
    ]);
  }
}

export const planReview = new PlanReview();
