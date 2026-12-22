import type {
  CompactionProgress,
  CompactionReason,
  CompactionTrigger,
} from "../../../shared/compaction";
import type { LoopEvent } from "./types";

/** What a request already says about the compaction it asks for. */
export interface CompactionOrigin {
  /** Set when a row for it is already on screen: scheduled or started by the caller. */
  id?: string | undefined;
  trigger?: CompactionTrigger | undefined;
  focus?: string | undefined;
  /** The caller has announced the start itself. */
  started?: boolean | undefined;
}

/**
 * One compaction from its announcement to exactly one end. Nothing is announced for a step
 * that never summarizes, so a routine context check leaves no trace.
 */
export class CompactionLife {
  id: string | undefined;
  trigger: CompactionTrigger = "automatic";
  #focus: string | undefined;
  #started = false;
  #open = false;

  constructor(private readonly emit: (event: LoopEvent) => void) {}

  adopt(origin: CompactionOrigin | undefined, trigger: CompactionTrigger): void {
    this.trigger = origin?.trigger ?? trigger;
    this.id = origin?.id;
    this.#focus = origin?.focus;
    this.#started = origin?.started === true;
    this.#open = this.id !== undefined;
  }

  start(before: number): void {
    if (this.#started) return;
    this.#started = this.#open = true;
    this.#report("started", { before });
  }

  /** `context.compacted` was emitted: that is the end. */
  completed(): void {
    this.#open = false;
  }

  end(reason: CompactionReason, error?: unknown): void {
    if (!this.#open) return;
    this.#open = false;
    this.#report(reason === "aborted" ? "cancelled" : "failed", {
      reason,
      ...(error instanceof Error && reason === "error" ? { detail: error.message } : {}),
    });
  }

  #report(status: CompactionProgress["status"], extra: Partial<CompactionProgress>): void {
    this.id ??= `c_${crypto.randomUUID()}`;
    this.emit({
      type: "context.compaction",
      id: this.id,
      status,
      trigger: this.trigger,
      ...(this.#focus ? { focus: this.#focus } : {}),
      ...extra,
    });
  }
}
