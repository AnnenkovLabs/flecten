import { z } from "zod";
import prompt from "../../../prompts/task-progress.md" with { type: "text" };
import { projectTaskProgress, type TaskProgress } from "../../../shared/task-progress";
import type { ModelProvider, ModelRequest } from "../../providers/types";
import { abortable } from "../../util/abort";
import type { LoopEvent } from "../loop/types";
import { serviceModelStream } from "../services/model";
import type { Services } from "../services/registry";
import type { SessionEvent, Usage } from "../types";

const Answer = z
  .object({
    percent: z.number().int().min(0).max(95),
    confidence: z.enum(["low", "medium", "high"]),
  })
  .strict();

export interface ProbeInput {
  request: ModelRequest;
  provider: ModelProvider;
  services?: Services | undefined;
  signal: AbortSignal;
  stopSignal?: AbortSignal | undefined;
  usage: Usage;
  emit(event: LoopEvent): void;
}

interface RuntimeCounts {
  successes: number;
  failures: number;
  pages: number;
  delegated: number;
  revisions: number;
  retries: number;
}

function suffix(p: TaskProgress, now: number, previousMs: number, counts: RuntimeCounts): string {
  const elapsed = projectTaskProgress(p, now).elapsedMs;
  const detail = p.detail;
  return [
    prompt.trim(),
    `- Active seconds: ${Math.floor(elapsed / 1000)}. Wall seconds: ${Math.floor((now - p.startedAt) / 1000)}.`,
    `- Active seconds since last sample or start: ${Math.floor((elapsed - previousMs) / 1000)}.`,
    `- Productive rounds: ${p.rounds}. Verification: ${p.check}.`,
    `- Since this run began: ${counts.successes} successful tool calls, ${counts.failures} failed, ${counts.retries} provider retries.`,
    `- Completed pages: ${counts.pages}. Successful delegated tasks: ${counts.delegated}. Scope revisions: ${counts.revisions}.`,
    ...(detail && detail.unit !== "rounds"
      ? [`- ${detail.unit}: ${detail.done} of ${detail.total ?? "unknown"}.`]
      : []),
  ].join("\n");
}

// ponytail: bound spend even on long runs. Tune with cache receipts and held-out trajectories.
const MIN_CACHED_SHARE = 0.75;
const MIN_ACTIVE_MS = 30_000;
const INTERVAL_MS = 90_000;
const MAX_SAMPLES = 4;
const TIMEOUT_MS = 12_000;

/** One small branch off an already served input. No tools, retries, transcript writes or user text. */
export class ProgressProbe {
  #samples = 0;
  #lastMs = 0;
  #rounds = 0;
  #pending: AbortController | undefined;
  #cold = false;

  readonly #counts: RuntimeCounts = {
    successes: 0,
    failures: 0,
    pages: 0,
    delegated: 0,
    revisions: 0,
    retries: 0,
  };

  note(event: SessionEvent): void {
    if (event.type === "tool.finished") {
      if (event.result.ok) this.#counts.successes++;
      else this.#counts.failures++;
    } else if (event.type === "provider.retry") this.#counts.retries++;
    else if (event.type === "context.compacted" && event.page !== undefined) this.#counts.pages++;
    else if (event.type === "subagent.finished" && event.result.ok && !event.cancelled)
      this.#counts.delegated++;
    else if (
      event.type === "steer.applied" ||
      (event.type === "session.started" && event.actor === "twin")
    )
      this.#counts.revisions++;
  }

  cancel(): void {
    this.#pending?.abort();
  }

  sample(
    input: ProbeInput,
    progress: TaskProgress,
    accept: (estimate: NonNullable<TaskProgress["estimate"]>) => void,
  ): void {
    const now = Date.now();
    const elapsed = projectTaskProgress(progress, now).elapsedMs;
    if (
      process.env.FLECTEN_NO_PROGRESS_PROBE === "1" ||
      this.#pending ||
      this.#cold ||
      this.#samples >= MAX_SAMPLES ||
      progress.status !== "running" ||
      progress.phase !== "working" ||
      progress.attention ||
      elapsed < (this.#samples ? this.#lastMs + INTERVAL_MS : MIN_ACTIVE_MS) ||
      progress.rounds < this.#rounds + 2 ||
      input.signal.aborted ||
      input.stopSignal?.aborted ||
      input.usage.input <= 0 ||
      input.usage.cached < input.usage.input * MIN_CACHED_SHARE ||
      !input.request.promptCacheKey ||
      input.request.maxTokens < 768
    )
      return;

    const controller = new AbortController();
    this.#pending = controller;
    const signal = AbortSignal.any([
      controller.signal,
      input.signal,
      ...(input.stopSignal ? [input.stopSignal] : []),
      AbortSignal.timeout(TIMEOUT_MS),
    ]);
    const request: ModelRequest = {
      ...input.request,
      messages: [
        ...input.request.messages,
        {
          role: "user",
          synthetic: true,
          ephemeral: true,
          content: suffix(progress, now, this.#lastMs, this.#counts),
        },
      ],
      maxTokens: 256,
      purpose: "progress",
    };
    this.#samples++;
    this.#lastMs = elapsed;
    this.#rounds = progress.rounds;
    void this.#run(input, request, signal)
      .then((answer) => {
        if (!signal.aborted && answer && answer.confidence !== "low")
          accept({ percent: answer.percent, confidence: answer.confidence, at: now });
      })
      .catch(() => {
        if (!controller.signal.aborted) this.#cold = true;
      })
      .finally(() => {
        if (this.#pending === controller) this.#pending = undefined;
      });
  }

  async #run(input: ProbeInput, request: ModelRequest, signal: AbortSignal) {
    let text = "";
    let received = false;
    let finished = false;
    let invalid = false;
    const stream = serviceModelStream(input.provider, request, signal, input.services);
    const read = async () => {
      for await (const event of stream) {
        if (signal.aborted) break;
        if (event.type === "text") {
          if (text.length + event.delta.length > 512) invalid = true;
          else text += event.delta;
        }
        if (
          event.type === "tool_call" ||
          event.type === "tool_call_progress" ||
          event.type === "route"
        )
          invalid = true;
        if (event.type === "done") finished = event.reason === "end";
        if (event.type !== "usage") continue;
        const { input: tokens, output, cached, reasoning, cacheWrite } = event;
        received = true;
        if (!tokens || cached < tokens * MIN_CACHED_SHARE) this.#cold = true;
        input.emit({
          type: "usage",
          purpose: "progress",
          provider: event.provider ?? input.provider.id,
          model: event.model ?? request.model,
          usage: {
            input: tokens,
            output,
            cached,
            ...(reasoning === undefined ? {} : { reasoning }),
            ...(cacheWrite === undefined ? {} : { cacheWrite }),
          },
        });
      }
    };
    try {
      await abortable(read(), signal);
      if (invalid || !finished || !received) return;
      return Answer.parse(JSON.parse(text));
    } finally {
      if (!received) {
        this.#cold = true;
        input.emit({
          type: "usage.unavailable",
          purpose: "progress",
          provider: input.provider.id,
          model: request.model,
        });
      }
    }
  }
}
