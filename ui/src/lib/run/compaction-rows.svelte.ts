import type { CompactionItem, ThreadItem } from "../types";
import { applyCompaction, type CompactionEvent, settleCompactions } from "./compaction-row";

/** The compactions of the thread on screen. */
export class CompactionRows {
  /** Rows that were scheduled or running, so a finished run does not walk the whole thread. */
  #open = $state<CompactionItem[]>([]);
  /** False once the core said there is nothing to compact; any new reading asks again. */
  compactable = $state(true);

  constructor(private readonly sealActivity: (timestamp: number) => void) {}

  apply(items: ThreadItem[], event: CompactionEvent, owner?: "worker", timestamp = Date.now()) {
    const { row, placed } = applyCompaction(items, event, owner, timestamp);
    const others = this.#open.filter((other) => other !== row);
    this.#open = row.state === "scheduled" || row.state === "running" ? [...others, row] : others;
    if (placed) this.sealActivity(timestamp);
  }

  /** A run of this role ended without saying how its compaction did. */
  settle(owner?: "worker"): void {
    settleCompactions(this.#open, owner);
  }

  /** The core process is gone, and with it everything it was doing. */
  lost(): void {
    settleCompactions(this.#open, undefined, true);
    settleCompactions(this.#open, "worker", true);
  }

  clear(): void {
    this.#open = [];
    this.compactable = true;
  }

  /** A summary is being written right now, by either role. */
  get running(): boolean {
    return this.#open.some((row) => row.state === "running");
  }
}
