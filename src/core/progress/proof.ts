export type TaskGate = "checks" | "criteria" | "review";

const MAX_FILES = 2_000;

/**
 * What stands between a finished task and 100%: edits that still need a passing check, and the
 * gates the harness named. A check is a shell command that exited with a code, the same reading
 * the completion verifier uses.
 */
// ponytail: any shell command after the last edit counts as a check. Narrow it to verification
// commands once the tool layer reports them as typed results.
export class ProofLedger {
  readonly #files = new Set<string>();
  readonly #required = new Set<TaskGate>();
  readonly #passed = new Set<TaskGate>();
  #edits = 0;
  #editedSinceCheck = false;
  #lastCheck: "passed" | "failed" | undefined;

  /** Distinct files the task changed. */
  get files(): number {
    return this.#files.size;
  }

  get edited(): boolean {
    return this.#edits > 0;
  }

  /** Gates named so far, and how many of them hold. */
  get gates(): { done: number; total: number } {
    let done = 0;
    for (const gate of this.#required) if (this.#passed.has(gate)) done += 1;
    return { done, total: this.#required.size };
  }

  /** Records an edit and returns how many of its paths are new to the task. */
  edit(paths: readonly string[]): number {
    this.#edits += 1;
    this.#editedSinceCheck = true;
    this.#passed.delete("checks");
    let fresh = 0;
    for (const path of paths) {
      if (this.#files.has(path) || this.#files.size >= MAX_FILES) continue;
      this.#files.add(path);
      fresh += 1;
    }
    return fresh;
  }

  /** Records a finished check and returns whether a passing one covers edits made before it. */
  check(passed: boolean): boolean {
    if (!passed) {
      this.#lastCheck = "failed";
      this.#passed.delete("checks");
      return false;
    }
    const covers = this.#editedSinceCheck;
    this.#lastCheck = "passed";
    this.#editedSinceCheck = false;
    return covers;
  }

  /** Every edit is followed by a passing check. */
  editsChecked(): boolean {
    return this.#edits > 0 && this.#lastCheck === "passed" && !this.#editedSinceCheck;
  }

  /** The last 5% is proof: nothing was edited, or a check passed after the last edit. */
  proven(): boolean {
    return this.#edits === 0 || this.editsChecked();
  }

  require(gate: TaskGate): void {
    this.#required.add(gate);
  }

  /** Marks a gate as holding; false when it already did. */
  pass(gate: TaskGate): boolean {
    this.#required.add(gate);
    if (this.#passed.has(gate)) return false;
    this.#passed.add(gate);
    return true;
  }

  fail(gate: TaskGate): void {
    this.#required.add(gate);
    this.#passed.delete(gate);
  }

  /** Reopened work: the gates held for its earlier state and have to hold again. */
  reopen(): void {
    this.#required.clear();
    this.#passed.clear();
  }
}
