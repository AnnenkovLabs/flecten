import { createHash } from "node:crypto";
import editPingPong from "../../../prompts/loop/edit-ping-pong.md" with { type: "text" };
import freshHypothesis from "../../../prompts/loop/stuck-fresh-hypothesis.md" with { type: "text" };
import type { ToolCall, ToolResult } from "../types";
import { CommandRepeatTracker, type RepeatKind } from "./command-repeat";

export type StuckKind = RepeatKind | "edit_ping_pong";

/** What the run does after a detection: think harder first, then change the approach. */
export type StuckEscalation = "raise_reasoning" | "fresh_hypothesis";

export interface StuckDetection {
  readonly kind: StuckKind;
  readonly escalation: StuckEscalation;
  readonly notice: string;
  readonly abort?: boolean;
}

const LADDER: readonly StuckEscalation[] = ["raise_reasoning", "fresh_hypothesis"];
const MAX_STATES_PER_FILE = 12;
const MAX_TRACKED_FILES = 64;
const PING_PONG = editPingPong.trim();
const FRESH_HYPOTHESIS = freshHypothesis.trim();

function contentHash(content: string): string {
  return createHash("sha1").update(content).digest("hex");
}

/**
 * Five stuck signatures: the four repeat patterns of CommandRepeatTracker plus edit ping-pong,
 * where a file returns to an earlier content state (A -> B -> A). Each detection climbs one step
 * of the escalation ladder; oscillation and ping-pong start one step higher.
 */
export class StuckDetector {
  readonly #repeats: CommandRepeatTracker;

  constructor(pollThreshold?: number) {
    this.#repeats = new CommandRepeatTracker(pollThreshold);
  }
  readonly #states = new Map<string, string[]>();
  #detections = 0;

  detections(): number {
    return this.#detections;
  }

  observe(call: ToolCall, result: ToolResult): StuckDetection | undefined {
    const hit = this.#repeats.observe(call, result);
    return hit ? this.#escalate(hit.kind, hit.notice, hit.abort) : undefined;
  }

  /** Record the content a successful file mutation left behind. */
  observeFileState(path: string, content: string): StuckDetection | undefined {
    const key = path.replaceAll("\\", "/");
    const hash = contentHash(content);
    const history = this.#states.get(key) ?? [];
    if (history.at(-1) === hash) return undefined;
    const reverted = history.slice(0, -1).includes(hash);
    history.push(hash);
    if (history.length > MAX_STATES_PER_FILE) history.shift();
    this.#states.delete(key);
    this.#states.set(key, history);
    if (this.#states.size > MAX_TRACKED_FILES) {
      const oldest = this.#states.keys().next().value;
      if (oldest !== undefined) this.#states.delete(oldest);
    }
    if (!reverted) return undefined;
    return this.#escalate("edit_ping_pong", PING_PONG.replaceAll("{{path}}", key));
  }

  #escalate(kind: StuckKind, notice: string, abort?: boolean): StuckDetection {
    const severe = kind === "oscillating_cycle" || kind === "edit_ping_pong";
    const step = Math.min(LADDER.length - 1, this.#detections + (severe ? 1 : 0));
    this.#detections += 1;
    const escalation = LADDER[step] ?? "fresh_hypothesis";
    const text = escalation === "raise_reasoning" ? notice : `${notice}\n\n${FRESH_HYPOTHESIS}`;
    return { kind, escalation, notice: text, ...(abort ? { abort: true } : {}) };
  }
}
