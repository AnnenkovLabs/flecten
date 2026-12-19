import type { PendingQuestion, QuestionResolution } from "../../shared/question";
import type { TwinEpisode } from "../../shared/twin";
import { describeStep, workSummary } from "../twin/episodes";

type Open = Omit<TwinEpisode, "after">;

/** What was asked, what else was offered and what I picked: a choice is taste without a word of it. */
function answerText(question: PendingQuestion, resolution: QuestionResolution): string {
  const picked = new Map(resolution.answers.map((answer) => [answer.id, answer]));
  return question.questions
    .flatMap((item) => {
      const answer = picked.get(item.id);
      const chosen = [
        ...(answer?.values ?? []),
        ...(answer?.customText ? [answer.customText] : []),
      ];
      if (!chosen.length) return [];
      const others = item.options
        .map(({ label }) => label)
        .filter((label) => !chosen.includes(label));
      return [
        `Asked: ${item.question}`,
        `I chose: ${chosen.join(", ")}`,
        ...(others.length ? [`Over: ${others.join(", ")}`] : []),
      ];
    })
    .concat(resolution.note ? [`I added: ${resolution.note}`] : [])
    .join("\n");
}

/**
 * Ties every word of mine to the work around it. Words open an episode with the steps that led
 * to them; the steps that follow close it. Nothing here looks at tone: a calm edit counts too.
 */
export class TwinRecorder {
  readonly #questions = new Map<string, PendingQuestion>();
  #steps: string[] = [];
  #reply = "";
  #spoke = false;
  #open: Open[] = [];

  /** Returns the episodes these words close. */
  human(sessionId: string, text: string): TwinEpisode[] {
    const closed = this.finish();
    const before = workSummary(this.#steps);
    if (text.trim())
      this.#open.push({
        sessionId,
        text: text.slice(0, 16_000),
        reference: `session:${sessionId}`,
        ...(before ? { before } : {}),
        ...(this.#reply ? { precedingAssistant: this.#reply.slice(-4000) } : {}),
      });
    this.#steps = [];
    this.#spoke = false;
    return closed;
  }

  step(name: string, args: unknown): void {
    this.#steps.push(describeStep(name, args));
    if (this.#steps.length > 200) this.#steps.shift();
  }

  reply(text: string): void {
    this.#reply = text;
    this.#spoke = true;
  }

  asked(question: PendingQuestion): void {
    this.#questions.set(question.id, question);
  }

  answered(sessionId: string, resolution: QuestionResolution): TwinEpisode[] {
    const question = this.#questions.get(resolution.id);
    this.#questions.delete(resolution.id);
    if (!question || resolution.status !== "answered") return [];
    const text = answerText(question, resolution);
    return text ? this.human(sessionId, text) : [];
  }

  /** The agent stopped: what it did since my last words is what they led to. */
  finish(): TwinEpisode[] {
    const work = workSummary(this.#steps);
    const after = [
      ...(work ? [work] : []),
      ...(this.#spoke ? [`Reply: ${this.#reply.slice(0, 1200)}`] : []),
    ]
      .join("\n")
      .slice(0, 4000);
    const closed = this.#open.map((episode) => ({ ...episode, ...(after ? { after } : {}) }));
    this.#open = [];
    return closed;
  }

  lastStep(): string | undefined {
    return this.#steps.at(-1);
  }
}
