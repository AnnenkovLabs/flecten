import type { PendingQuestion } from "../../../../shared/question";
import type { SessionState } from "../../../../shared/session-state";
import { isPlanQuestion, planReview } from "../plan-review.svelte";

export interface PendingQuestionItem {
  id: string;
  sessionId: string;
  owner?: "worker";
  question: PendingQuestion;
  resolving?: boolean;
  error?: string;
}

/** Reactive pending interactive questions for the active conversation (Talker + Worker). */
export class QuestionsView {
  items = $state<PendingQuestionItem[]>([]);

  reset(): void {
    this.items = [];
  }

  request(sessionId: string, question: PendingQuestion, owner?: "worker"): void {
    if (this.items.some((entry) => entry.id === question.id)) return;
    this.items.push({
      id: question.id,
      sessionId,
      ...(owner ? { owner } : {}),
      question,
    });
  }

  resolve(id: string): void {
    const index = this.items.findIndex((entry) => entry.id === id);
    if (index >= 0) this.items.splice(index, 1);
  }

  syncState(state: SessionState, sessionId: string, owner?: "worker"): void {
    const incoming = state.questions ?? [];
    const incomingIds = new Set(incoming.map((entry) => entry.id));
    const resolvedIds = new Set((state.questionResolutions ?? []).map((entry) => entry.id));
    this.items = this.items.filter((entry) => {
      if (resolvedIds.has(entry.id)) return false;
      if (entry.owner === owner && !incomingIds.has(entry.id)) return false;
      return true;
    });
    for (const question of incoming) {
      if (!resolvedIds.has(question.id)) this.request(sessionId, question, owner);
    }
  }

  clearOwner(owner?: "worker"): void {
    this.items = this.items.filter((entry) => entry.owner !== owner);
  }

  /** While a plan waits, a message in the composer is the user's word on it. */
  takeFeedback(text: string, attachments: number): boolean {
    const plan = this.items.find(isPlanQuestion);
    if (!plan || attachments > 0 || text.startsWith("/")) return false;
    planReview.answer(plan, { note: text.trim() });
    return true;
  }

  applyEvent(
    event:
      | { type: "question.requested"; sessionId: string; question: PendingQuestion }
      | { type: "question.resolved"; resolution: { id: string } },
  ): "requested" | "resolved" {
    if (event.type === "question.requested") {
      this.request(event.sessionId, event.question);
      return "requested";
    }
    this.resolve(event.resolution.id);
    return "resolved";
  }
}
