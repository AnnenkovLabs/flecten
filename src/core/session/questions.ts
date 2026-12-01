import type {
  PendingQuestion,
  QuestionAnswer,
  QuestionGate,
  QuestionPrompt,
  QuestionResolution,
} from "../../../shared/question";
import type { Event, SessionId } from "../types";

type Waiter = {
  question: PendingQuestion;
  finish(resolution: QuestionResolution): void;
};

/**
 * Holds interactive `ask` tool calls (both blocking and non-blocking background questions)
 * until the user submits answers, dismisses the card, or stops the run / closes the session.
 * Mirrors ApprovalWaiters without coupling user input to permissions.
 */
export class QuestionWaiters {
  readonly #waiting = new Map<string, Waiter>();
  readonly #resolved: QuestionResolution[] = [];
  readonly #emit: (event: Event) => void;

  constructor(emit: (event: Event) => void) {
    this.#emit = emit;
  }

  gate(sessionId: SessionId): QuestionGate {
    return {
      ask: (prompt, signal) => this.#wait(sessionId, prompt, signal),
      askBackground: (prompt) => this.#postBackground(sessionId, prompt),
    };
  }

  get(id: string): PendingQuestion | undefined {
    const waiter = this.#waiting.get(id);
    return waiter ? structuredClone(waiter.question) : undefined;
  }

  respond(id: string, answers: QuestionAnswer[], note?: string): QuestionResolution | undefined {
    const waiter = this.#waiting.get(id);
    if (!waiter) return undefined;
    const resolution: QuestionResolution = {
      id,
      status: "answered",
      answers,
      ...(note && note.trim().length > 0 ? { note: note.trim() } : {}),
    };
    this.#waiting.delete(id);
    waiter.finish(resolution);
    return resolution;
  }

  dismiss(id: string, note?: string): QuestionResolution | undefined {
    const waiter = this.#waiting.get(id);
    if (!waiter) return undefined;
    const resolution: QuestionResolution = {
      id,
      status: "dismissed",
      answers: [],
      ...(note && note.trim().length > 0 ? { note: note.trim() } : {}),
    };
    this.#waiting.delete(id);
    waiter.finish(resolution);
    return resolution;
  }

  pending(): PendingQuestion[] {
    return structuredClone([...this.#waiting.values()].map(({ question }) => question));
  }

  pendingIds(): string[] {
    return [...this.#waiting.keys()];
  }

  blockingPendingIds(): string[] {
    return [...this.#waiting.values()]
      .filter(({ question }) => !question.background)
      .map(({ question }) => question.id);
  }

  resolutions(): QuestionResolution[] {
    return structuredClone(this.#resolved);
  }

  dispose(): void {
    const entries = [...this.#waiting.entries()];
    this.#waiting.clear();
    for (const [id, waiter] of entries) {
      waiter.finish({ id, status: "aborted", answers: [] });
    }
  }

  #recordResolution(sessionId: SessionId, resolution: QuestionResolution): void {
    this.#resolved.push(resolution);
    if (this.#resolved.length > 100) this.#resolved.shift();
    this.#emit({ type: "question.resolved", sessionId, resolution });
  }

  #postBackground(sessionId: SessionId, prompt: QuestionPrompt): PendingQuestion {
    const question: PendingQuestion = {
      id: prompt.id,
      ...(prompt.callId ? { callId: prompt.callId } : {}),
      ...(prompt.actor ? { actor: prompt.actor } : {}),
      background: true,
      questions: prompt.questions,
      createdAt: Date.now(),
    };
    this.#waiting.set(prompt.id, {
      question,
      finish: (resolution) => {
        this.#recordResolution(sessionId, resolution);
      },
    });
    this.#emit({ type: "question.requested", sessionId, question });
    return structuredClone(question);
  }

  #wait(
    sessionId: SessionId,
    prompt: QuestionPrompt,
    signal: AbortSignal,
  ): Promise<QuestionResolution> {
    if (signal.aborted) {
      return Promise.resolve({ id: prompt.id, status: "aborted", answers: [] });
    }
    return new Promise<QuestionResolution>((resolve) => {
      const finish = (resolution: QuestionResolution): void => {
        signal.removeEventListener("abort", onAbort);
        this.#recordResolution(sessionId, resolution);
        resolve(resolution);
      };
      const onAbort = (): void => {
        if (!this.#waiting.has(prompt.id)) return;
        this.#waiting.delete(prompt.id);
        finish({ id: prompt.id, status: "aborted", answers: [] });
      };
      const question: PendingQuestion = {
        id: prompt.id,
        ...(prompt.callId ? { callId: prompt.callId } : {}),
        ...(prompt.actor ? { actor: prompt.actor } : {}),
        questions: prompt.questions,
        createdAt: Date.now(),
      };
      this.#waiting.set(prompt.id, { question, finish });
      signal.addEventListener("abort", onAbort, { once: true });
      this.#emit({ type: "question.requested", sessionId, question });
      if (signal.aborted) onAbort();
    });
  }
}
