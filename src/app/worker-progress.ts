import { wrapUntrusted } from "../core/loop/tool-message";
import type { SessionEvent } from "../core/types";

export const DEFAULT_PROGRESS_INTERVAL_MS = 150_000;

const INTERNAL_TOOLS = new Set(["worker", "ask_talker", "criterion", "context"]);
const MAX_RECENT_ITEMS = 8;
const MAX_SNIPPET = 280;
const MAX_PAGE_SUMMARY = 1_400;

function collapseSpaces(text: string): string {
  let out = "";
  let gap = false;
  for (const char of text) {
    if (char.trim().length === 0) {
      gap = out.length > 0;
      continue;
    }
    if (gap) out += " ";
    gap = false;
    out += char;
  }
  return out;
}

function compactText(text: string, limit: number): string {
  const collapsed = collapseSpaces(text);
  return collapsed.length <= limit ? collapsed : `${collapsed.slice(0, limit - 3)}...`;
}

function targetOf(args: unknown): string {
  if (!args || typeof args !== "object" || Array.isArray(args)) return "";
  const record = args as Record<string, unknown>;
  for (const key of ["path", "file", "command", "pattern", "query", "url", "role", "name"]) {
    const value = record[key];
    if (typeof value === "string" && value.trim().length > 0) {
      return compactText(value, 96);
    }
  }
  return "";
}

/** Collects meaningful Worker milestones between Talker progress updates without dumping raw logs. */
export class WorkerProgressTracker {
  #actions: string[] = [];
  #failures: string[] = [];
  #checkpoints: string[] = [];
  #subagents: string[] = [];
  #errors: string[] = [];
  #note = "";
  #completedTools = 0;
  #failedTools = 0;
  #dirty = false;

  get hasPending(): boolean {
    return this.#dirty;
  }

  reset(): void {
    this.#actions = [];
    this.#failures = [];
    this.#checkpoints = [];
    this.#subagents = [];
    this.#errors = [];
    this.#note = "";
    this.#completedTools = 0;
    this.#failedTools = 0;
    this.#dirty = false;
  }

  observe(event: SessionEvent): boolean {
    switch (event.type) {
      case "tool.finished": {
        if (INTERNAL_TOOLS.has(event.call.name)) return false;
        this.#completedTools += 1;
        const target = targetOf(event.call.args);
        const label = target ? `${event.call.name} (${target})` : event.call.name;
        if (event.result.ok) {
          this.#push(this.#actions, `- ${label} [ok, ${event.call.id}]`);
        } else {
          this.#failedTools += 1;
          const detail = compactText(event.result.error ?? event.result.output, 140);
          this.#push(
            this.#failures,
            `- ${label} [failed, ${event.call.id}]${detail ? `: ${detail}` : ""}`,
          );
        }
        this.#dirty = true;
        return true;
      }
      case "context.compacted": {
        if (event.page === undefined) return false;
        this.#checkpoints = [
          ...this.#checkpoints.slice(-2),
          `Page ${event.page}: ${compactText(event.summary, MAX_PAGE_SUMMARY)}`,
        ];
        this.#dirty = true;
        return true;
      }
      case "subagent.started": {
        this.#push(
          this.#subagents,
          `- Subagent started: ${event.subagent.name || event.subagent.agent} (${event.subagent.id})`,
        );
        this.#dirty = true;
        return true;
      }
      case "subagent.finished": {
        const summary = compactText(event.result.summary || event.result.error || "", 140);
        const status = event.result.ok ? "finished" : "failed";
        this.#push(
          this.#subagents,
          `- Subagent ${status}: ${event.id}${summary ? ` (${summary})` : ""}`,
        );
        this.#dirty = true;
        return true;
      }
      case "message.finished": {
        const snippet = compactText(event.text, MAX_SNIPPET);
        if (snippet.length > 0) this.#note = snippet;
        return false;
      }
      case "error": {
        this.#push(this.#errors, `- ${compactText(event.message, 240)}`);
        this.#dirty = true;
        return true;
      }
      case "approval.resolved":
        return this.#dirty;
      default:
        return false;
    }
  }

  take(workerId: string): string | undefined {
    if (!this.#dirty) return undefined;
    const sections: string[] = [
      `Worker progress update (still running). Completed calls since last update: ${this.#completedTools}${this.#failedTools > 0 ? ` (${this.#failedTools} failed)` : ""}.`,
    ];
    if (this.#checkpoints.length > 0) {
      sections.push(`Completed milestones:\n${this.#checkpoints.join("\n")}`);
    }
    if (this.#actions.length > 0) {
      sections.push(`Recent actions:\n${this.#actions.join("\n")}`);
    }
    if (this.#failures.length > 0) {
      sections.push(`Failures encountered:\n${this.#failures.join("\n")}`);
    }
    if (this.#subagents.length > 0) {
      sections.push(`Subagents:\n${this.#subagents.join("\n")}`);
    }
    if (this.#errors.length > 0) {
      sections.push(`Errors:\n${this.#errors.join("\n")}`);
    }
    if (this.#note) {
      sections.push(`Latest internal note: ${this.#note}`);
    }
    this.reset();
    return wrapUntrusted(sections.join("\n\n").slice(0, 4_000), { source: "mcp", ref: workerId });
  }

  #push(list: string[], line: string): void {
    list.push(line);
    if (list.length > MAX_RECENT_ITEMS) list.splice(0, list.length - MAX_RECENT_ITEMS);
  }
}

/** Coalesces Worker milestones and arms a throttled wake-up timer for Talker status replies. */
export class WorkerProgressScheduler {
  readonly #tracker = new WorkerProgressTracker();
  readonly #intervalMs: number;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #lastWakeAt = 0;

  constructor(
    private readonly workerId: string,
    intervalMs = DEFAULT_PROGRESS_INTERVAL_MS,
  ) {
    this.#intervalMs = Math.max(0, intervalMs);
  }

  start(): void {
    this.clear();
    this.#lastWakeAt = Date.now();
  }

  markTalkerActivity(): void {
    this.#lastWakeAt = Date.now();
  }

  observe(event: SessionEvent): boolean {
    return this.#tracker.observe(event);
  }

  takeNotice(): string | undefined {
    const update = this.#tracker.take(this.workerId);
    if (!update) return undefined;
    this.clear(false);
    this.#lastWakeAt = Date.now();
    return update;
  }

  arm(canWake: () => boolean, onWake: (update: string) => void): void {
    if (this.#timer || !this.#tracker.hasPending || !canWake()) return;
    const delay = Math.max(0, this.#lastWakeAt + this.#intervalMs - Date.now());
    this.#timer = setTimeout(() => {
      this.#timer = undefined;
      if (!canWake()) return;
      const update = this.#tracker.take(this.workerId);
      if (!update) return;
      this.#lastWakeAt = Date.now();
      onWake(update);
    }, delay);
    this.#timer.unref?.();
  }

  clear(resetTracker = true): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (resetTracker) this.#tracker.reset();
  }
}
