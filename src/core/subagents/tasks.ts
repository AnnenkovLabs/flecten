import { type SubagentInfo, subagentIdentity } from "../../../shared/subagents";
import type { SubagentInvocation, SubagentRunnerFactory } from "../../tools/task/run";
import type { Event, ReasoningEffort } from "../types";
import { emptyUsage } from "../types/message";
import type { SubagentRunResult } from "./types";

export function withSubagentReasoning(
  options: {
    subagentRunnerFactory?: SubagentRunnerFactory | undefined;
    providerId: string;
    model: string;
    variant?: string | undefined;
  },
  reasoning: ReasoningEffort | undefined,
): { subagentRunnerFactory?: SubagentRunnerFactory } {
  const factory = options.subagentRunnerFactory;
  if (!factory || !reasoning) return {};
  const parent = {
    provider: options.providerId,
    model: options.model,
    ...(options.variant ? { variant: options.variant } : {}),
  };
  return {
    subagentRunnerFactory: (toolCtx) => {
      const invocation = factory(toolCtx);
      return {
        ...invocation,
        runChild: (request) =>
          invocation.runChild({
            ...request,
            parentModel: { ...parent, ...request.parentModel, reasoning },
          }),
      };
    },
  };
}

export const MAX_COMPLETED_SUBAGENTS = 32;
const MAX_LIST_SUMMARY_CHARS = 500;
const MAX_LIST_ERROR_CHARS = 300;

interface Task {
  info: SubagentInfo;
  controller: AbortController;
  promise: Promise<SubagentRunResult>;
  result?: SubagentRunResult;
}

/** Children belong to the chat, independently of any individual parent run. */
export class SubagentTasks {
  readonly #tasks = new Map<string, Task>();
  readonly #maxCompleted: number;
  #nextIndex = 0;

  constructor(
    private readonly emit: (event: Event) => void,
    maxCompleted = MAX_COMPLETED_SUBAGENTS,
  ) {
    this.#maxCompleted = Math.max(1, maxCompleted);
  }

  get running(): number {
    return [...this.#tasks.values()].filter(
      (task) => !task.result && !task.controller.signal.aborted,
    ).length;
  }

  start(
    input: { agent: string; prompt: string; context?: string | undefined },
    invocation: SubagentInvocation,
    sessionId: string,
    callId: string,
  ): Task {
    const info: SubagentInfo = {
      id: `sa_${crypto.randomUUID()}`,
      callId,
      ...subagentIdentity(this.#nextIndex++),
      agent: input.agent,
      prompt: input.prompt,
    };
    const controller = new AbortController();
    const task: Task = {
      info,
      controller,
      promise: Promise.resolve({ ok: false, summary: "", usage: emptyUsage() }),
    };
    this.#tasks.set(info.id, task);
    this.emit({ type: "subagent.started", sessionId, subagent: info });
    const timer = setTimeout(() => controller.abort("Subagent time limit reached"), 30 * 60_000);
    timer.unref?.();
    task.promise = invocation.runner
      .run(input.agent, input.prompt, {
        runChild: invocation.runChild,
        signal: controller.signal,
        ...(input.context === undefined ? {} : { parentContext: input.context }),
        onEvent: (event) => this.emit({ type: "subagent.event", sessionId, id: info.id, event }),
      })
      .catch(
        (error: unknown): SubagentRunResult => ({
          ok: false,
          summary: "",
          usage: emptyUsage(),
          error: String(error),
        }),
      )
      .then((result) => {
        clearTimeout(timer);
        task.result = result;
        this.#pruneCompleted();
        this.emit({
          type: "subagent.finished",
          sessionId,
          id: info.id,
          result,
          cancelled: controller.signal.aborted,
        });
        return result;
      });
    return task;
  }

  list() {
    return [...this.#tasks.values()].map((task) => ({
      ...task.info,
      state: task.controller.signal.aborted
        ? "stopped"
        : task.result
          ? task.result.ok
            ? "succeeded"
            : "failed"
          : "running",
      ...(task.result
        ? {
            result: {
              ok: task.result.ok,
              summary: task.result.summary.slice(0, MAX_LIST_SUMMARY_CHARS),
              ...(task.result.error
                ? { error: task.result.error.slice(0, MAX_LIST_ERROR_CHARS) }
                : {}),
            },
          }
        : {}),
    }));
  }

  get(id: string): Task | undefined {
    return this.#tasks.get(id);
  }

  stop(id: string): boolean {
    const task = this.#tasks.get(id);
    if (!task || task.result || task.controller.signal.aborted) return false;
    task.controller.abort("Subagent stopped explicitly");
    return true;
  }

  stopAll(): number {
    let stopped = 0;
    for (const id of this.#tasks.keys()) {
      if (this.stop(id)) stopped += 1;
    }
    return stopped;
  }

  async dispose(): Promise<void> {
    this.stopAll();
    await Promise.allSettled([...this.#tasks.values()].map((task) => task.promise));
    this.#tasks.clear();
  }

  #pruneCompleted(): void {
    const completedIds: string[] = [];
    for (const [id, task] of this.#tasks) {
      if (task.result !== undefined) completedIds.push(id);
    }
    const excess = completedIds.length - this.#maxCompleted;
    for (let i = 0; i < excess; i += 1) {
      const id = completedIds[i];
      if (id !== undefined) this.#tasks.delete(id);
    }
  }
}
