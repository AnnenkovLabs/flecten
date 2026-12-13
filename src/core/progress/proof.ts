import type { TaskProgress } from "../../../shared/task-progress";

export type TaskGate = "criteria" | "review";

/** A revision loses old approvals. A task that never needed a check can finish without a shell. */
export class ProofLedger {
  readonly #files = new Set<string>();
  check: TaskProgress["check"];
  reviewed = false;
  criteria: boolean | undefined;

  constructor(prior?: TaskProgress) {
    this.check = prior && prior.check !== "absent" ? "required" : "absent";
  }

  get files(): number {
    return this.#files.size;
  }

  edit(paths: readonly string[]): void {
    this.check = "required";
    for (const path of paths) if (this.#files.size < 2_000) this.#files.add(path);
  }

  get gates(): { done: number; total: number } {
    return {
      done:
        Number(this.reviewed) + Number(this.check === "passed") + Number(this.criteria === true),
      total: 1 + Number(this.check !== "absent") + Number(this.criteria !== undefined),
    };
  }

  reopen(): void {
    this.reviewed = false;
    if (this.criteria !== undefined) this.criteria = false;
    if (this.check !== "absent") this.check = "required";
  }
}
