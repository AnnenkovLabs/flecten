import { TASK_PROGRESS_CAP, type TaskProgress } from "../../../shared/task-progress";

type Scope = { unit: "criteria" | "steps"; done: number; total: number; step?: string };

// ponytail: cold-start scale and review reserve are display priors, not measured task sizes.
// Calibrate on held-out traces. Never report activity or elapsed time as confirmed coverage.
const DEFAULT_ROUNDS = 6;
const WORK_SHARE = 0.85;
const SAMPLE_LIMIT = 21;

/** Use only prior successful tasks from this chat, with no extra reads or retained content. */
export class ActivityHistory {
  readonly #samples: number[] = [];

  record(progress: TaskProgress): void {
    if (progress.status !== "complete" || !progress.rounds) return;
    this.#samples.push(progress.rounds);
    if (this.#samples.length > SAMPLE_LIMIT) this.#samples.shift();
  }

  scale(): number {
    const sorted = [...this.#samples].sort((a, b) => a - b);
    return sorted.length >= 3
      ? Math.max(2, sorted[Math.floor(sorted.length / 2)] ?? DEFAULT_ROUNDS)
      : DEFAULT_ROUNDS;
  }
}

/** Scope is optional. A closed batch of useful actions is activity, not a deliverable. */
export class WorkTrack {
  #scope: Scope | undefined;
  #credited = 0;
  #base: number;
  #startRound: number;
  readonly #scale: number;
  rounds: number;
  confirmed: number;
  position: number;

  constructor(scale: number, prior?: TaskProgress) {
    this.#scale = scale;
    this.rounds = prior?.rounds ?? 0;
    this.#startRound = this.rounds;
    this.confirmed = prior?.confirmed ?? 0;
    this.#base = this.position = prior?.value ?? 0;
    const detail = prior?.detail;
    if (detail?.total && (detail.unit === "criteria" || detail.unit === "steps")) {
      this.#scope = {
        unit: detail.unit,
        done: detail.done,
        total: detail.total,
        ...(prior?.step ? { step: prior.step } : {}),
      };
      this.#credited = detail.done;
    }
  }

  get limit(): number {
    return this.#base + (TASK_PROGRESS_CAP - this.#base) * WORK_SHARE;
  }

  get scope(): Scope | undefined {
    return this.#scope;
  }

  reopen(shown: number): void {
    this.#base = this.position = shown;
    this.#startRound = this.rounds;
    this.#scope = undefined;
    this.#credited = 0;
  }

  /** Repeated reports and shrinking the denominator alone cannot earn another increment. */
  report(next: Scope, shown: number): number {
    if (this.#scope?.unit === "criteria" && next.unit === "steps") return 0;
    if (next.total === 0) {
      this.#scope = undefined;
      return 0;
    }
    if (this.#scope?.unit !== next.unit) this.#credited = 0;
    if (this.#scope && this.#scope.done === this.#scope.total && next.total > next.done)
      this.#base = this.position = shown;
    this.#scope = next;
    const finished = Math.max(0, next.done - this.#credited);
    this.#credited = Math.max(this.#credited, next.done);
    if (finished) {
      const share = finished / (finished + next.total - next.done);
      this.confirmed += (this.limit - this.confirmed) * share;
      this.position = Math.max(this.position, this.confirmed);
    }
    return finished;
  }

  round(): void {
    this.rounds++;
    this.position = Math.max(this.position, this.#activity(this.rounds));
  }

  /** A long sequence of searches cannot finish the task or even close an open criterion. */
  #activity(rounds: number): number {
    const n = rounds - this.#startRound;
    const scope = this.#scope;
    const room = scope ? 1 / Math.max(1, scope.total - scope.done) : 1;
    const floor = Math.max(this.confirmed, this.#base);
    return floor + (this.limit - floor) * room * (n / (n + this.#scale));
  }

  get next(): number {
    const scope = this.#scope;
    if (!scope) return this.#activity(this.rounds + 1);
    return this.confirmed + (this.limit - this.confirmed) / Math.max(1, scope.total - scope.done);
  }
}
