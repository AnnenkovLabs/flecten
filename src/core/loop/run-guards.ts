import { readFile, stat } from "node:fs/promises";
import { isAbsolute, resolve } from "node:path";
import { isObject } from "../../util/json";
import type { ToolCall, ToolResult } from "../types";
import { sandwichReasoning } from "./reasoning-policy";
import { StepReflectionTracker } from "./reflection";
import { type StuckDetection, StuckDetector } from "./stuck-detector";
import type { LoopOptions } from "./types";

export interface RunGuardOptions {
  /** Per-turn reasoning effort for model families trained with it. */
  reasoningSandwich?: boolean;
  /** Short reflection notices after failure or exploration streaks. */
  stepReflection?: boolean;
  onStuck?(kind: StuckDetection["kind"] | undefined): void;
}

const FILE_TOOLS = new Set(["edit", "write", "apply_patch", "notebook_edit", "batch_exec"]);
const SHELL_TOOLS = new Set(["bash", "terminal"]);
const MAX_STATE_BYTES = 1_000_000;
const MAX_STATE_FILES = 4;

function addPaths(target: Set<string>, value: unknown): void {
  if (typeof value === "string") {
    if (value.trim()) target.add(value.trim());
    return;
  }
  if (Array.isArray(value)) {
    for (const item of value) addPaths(target, item);
    return;
  }
  if (!isObject(value)) return;
  if (typeof value.path === "string") addPaths(target, value.path);
  if (Array.isArray(value.files)) addPaths(target, value.files);
  if (Array.isArray(value.edited)) addPaths(target, value.edited);
}

/** Paths a successful file mutation touched: result data first, the `path` argument second. */
export function mutatedPaths(call: Pick<ToolCall, "args">, result: Pick<ToolResult, "data">) {
  const paths = new Set<string>();
  addPaths(paths, result.data);
  if (paths.size === 0 && isObject(call.args)) addPaths(paths, call.args.path);
  return [...paths];
}

function joinNotices(parts: ReadonlyArray<string | undefined>): string | undefined {
  const text = parts.filter((part): part is string => Boolean(part)).join("\n\n");
  return text.length > 0 ? text : undefined;
}

/**
 * Per-run guards around the loop: the five-signature stuck detector with its escalation ladder,
 * step reflection and the reasoning sandwich. Notices only ever extend the newest tool result,
 * so earlier messages and the prompt cache stay intact.
 */
export class RunGuards {
  readonly #emit: LoopOptions["emit"];
  readonly #cwd: string;
  readonly #stuck: StuckDetector;
  readonly #reflection: StepReflectionTracker | undefined;
  #mutated = false;
  #boost = false;
  #fatalStuck: string | undefined;

  readonly #onStuck: RunGuardOptions["onStuck"];

  constructor(options: LoopOptions) {
    this.#emit = (event) => options.emit(event);
    this.#onStuck = options.guards?.onStuck;
    this.#stuck = new StuckDetector(this.#onStuck ? 3 : undefined);
    this.#cwd = options.toolContext.cwd;
    const visible = new Set(options.tools.specs().map((spec) => spec.name));
    this.#reflection = options.guards?.stepReflection
      ? new StepReflectionTracker({ batchExecAvailable: visible.has("batch_exec") })
      : undefined;
  }

  /** Options for the next model request, carrying this turn's reasoning effort. */
  turnOptions(options: LoopOptions, turn: number): LoopOptions {
    const boost = this.#boost;
    this.#boost = false;
    if (!options.guards?.reasoningSandwich) return options;
    const reasoning = sandwichReasoning({
      turn,
      hasMutations: this.#mutated,
      boost,
      base: options.reasoning,
    });
    return reasoning === undefined || reasoning === options.reasoning
      ? options
      : { ...options, reasoning };
  }

  fatalStuck(): string | undefined {
    return this.#fatalStuck;
  }

  /** Observe one finished call in order and return its result with any trailing notices. */
  async observe(call: ToolCall, result: ToolResult): Promise<ToolResult> {
    const mutation =
      result.ok && FILE_TOOLS.has(call.name) && mutatedPaths(call, result).length > 0;
    if (mutation) this.#mutated = true;
    // A failed command after edits is a verification failure: think harder on the next turn.
    if (!result.ok && SHELL_TOOLS.has(call.name) && this.#mutated) this.#boost = true;
    const stuck =
      this.#stuck.observe(call, result) ??
      (mutation ? await this.#fileState(call, result) : undefined);
    if (stuck) {
      this.#boost = true;
      this.#emit({ type: "guard.stuck" });
      if (stuck.abort) {
        this.#fatalStuck = `Stopped repeated failing ${call.name} loop after repeated identical errors.`;
      }
    }
    this.#onStuck?.(stuck?.kind);
    const reflection = this.#reflection?.observe(call, result);
    const notice = joinNotices([result.notice, stuck?.notice, reflection]);
    return notice === undefined || notice === result.notice ? result : { ...result, notice };
  }

  async #fileState(call: ToolCall, result: ToolResult): Promise<StuckDetection | undefined> {
    for (const path of mutatedPaths(call, result).slice(0, MAX_STATE_FILES)) {
      const absolute = isAbsolute(path) ? path : resolve(this.#cwd, path);
      try {
        const info = await stat(absolute);
        if (!info.isFile() || info.size > MAX_STATE_BYTES) continue;
        const detection = this.#stuck.observeFileState(path, await readFile(absolute, "utf8"));
        if (detection) return detection;
      } catch {
        // Deleted or unreadable after the edit: there is no state to compare.
      }
    }
    return undefined;
  }
}
