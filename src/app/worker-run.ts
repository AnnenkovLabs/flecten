import type { Difficulty } from "../../shared/difficulty";
import { type Pace, RunClock } from "../core/session/run-clock";
import type { SessionHandle, SessionOptions } from "../core/session/session";
import type { ReasoningEffort, RunResult } from "../core/types";
import type { ConversationAcceptance } from "./conversation-acceptance";
import type { SessionTwinDriver } from "./session-twin";
import type { ResolvedWorkerAttachments } from "./worker-attachments";
import { runWorkerExecution } from "./worker-execution";
import type { WorkerNotices } from "./worker-notices";
import type { WorkerRecovery } from "./worker-recovery";
import type { WorkerWatchdog } from "./worker-watchdog";

/** A restart supersedes the old execution without renewing the assignment's clock. */
export class WorkerRun {
  executing = false;
  pendingReasoning: ReasoningEffort | undefined;
  /** Mode of the chat. Unlike reasoning it stays until the user changes it. */
  difficulty: Difficulty = "standard";
  lastTurnReason: string | undefined;
  clock: RunClock | undefined;
  result: RunResult | undefined;
  settled: Promise<void> | undefined;
  #epoch = 0;
  #restarted = false;
  #reasoning: ReasoningEffort | undefined;

  constructor(
    private readonly owner: {
      worker(): SessionHandle;
      options(): SessionOptions;
      twin(): SessionTwinDriver | undefined;
      workerId: string;
      acceptance: ConversationAcceptance;
      recovery: WorkerRecovery;
      notices: WorkerNotices;
      watchdog: WorkerWatchdog;
      publish(result: RunResult): void;
      report(error: unknown): void;
    },
  ) {}

  stop() {
    this.#epoch++;
    this.executing = false;
    this.owner.watchdog.clear();
    this.owner.notices.clear();
  }

  start(
    task: string,
    resume?: "resumed" | "continuation",
    attached?: ResolvedWorkerAttachments,
    pace: Pace | "restart" = {},
  ) {
    const { workerId, acceptance, notices, watchdog, publish, report } = this.owner;
    const worker = this.owner.worker();
    const options = this.owner.options();
    const twinDriver = this.owner.twin();
    if (pace !== "restart") {
      this.clock = new RunClock(pace, options.budgets?.maxWallClockMs);
      this.#restarted = false;
      this.#reasoning =
        this.clock.mode === "sprint"
          ? this.clock.effort(this.pendingReasoning ?? options.reasoning, options.reasoningLevels)
          : this.pendingReasoning;
      this.pendingReasoning = undefined;
    }
    this.result = undefined;
    notices.start();
    watchdog.start();
    this.executing = true;
    const epoch = ++this.#epoch;
    this.settled = runWorkerExecution(
      {
        worker,
        workerId,
        acceptance,
        ...(twinDriver ? { twinDriver } : {}),
        isActive: () => epoch === this.#epoch,
        resetTurnReason: () => {
          this.lastTurnReason = undefined;
        },
        lastTurnReason: () => this.lastTurnReason,
        publish,
        report,
      },
      {
        task,
        ...(this.#reasoning ? { reasoning: this.#reasoning } : {}),
        difficulty: this.difficulty,
        ...(resume ? { resume } : {}),
        ...(attached ? { attached } : {}),
      },
    ).finally(() => {
      if (epoch === this.#epoch) {
        this.executing = false;
        watchdog.clear();
      }
    });
    return this.settled;
  }

  async restart(incidentId: string, message: string, signal: AbortSignal) {
    const { watchdog, notices, workerId, acceptance, recovery } = this.owner;
    const worker = this.owner.worker();
    if (
      this.#restarted ||
      !this.executing ||
      !worker.isBusy() ||
      worker.peek().approvals ||
      worker.peek().jobs ||
      !watchdog.canRestart(incidentId)
    )
      throw new Error("No restartable Worker loop");
    this.#restarted = true;
    const epoch = ++this.#epoch;
    watchdog.clear();
    notices.clear();
    await worker.send({ type: "stop", mode: "force" });
    await this.settled;
    if (epoch !== this.#epoch) return { state: "stopped" };
    this.executing = false;
    acceptance.phase("stopped");
    signal.throwIfAborted();
    if (this.clock?.stopMs() === 0) throw new Error("Worker deadline reached");
    acceptance.reopen(message);
    this.start(`${acceptance.resume()}\n\n${recovery.markdown()}`, "resumed", undefined, "restart");
    return { workerId, state: "running" };
  }
}
