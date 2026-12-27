import type { AgentEvent } from "../agent-protocol";
import { requestAgent } from "../desktop";
import { countLabel } from "../format";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import type { AgentCheckpoint, AgentRestoreResult } from "../types";

type Response = Extract<AgentEvent, { type: "response" }>;

/** A restore that left files alone; the dialog asks whether to overwrite or include them. */
export interface RestorePrompt {
  sessionId: string;
  currentTaskOnly: boolean;
  id: string;
  target: "before" | "after";
  label: string;
  conflicts: string[];
  protectedPaths: string[];
}

export interface CheckpointHost {
  /** The task on screen: undo takes its latest checkpoint, not one of another task. */
  sessionId(): string | null;
  /** The sessions of the subagents of that task: their edits are its steps too. */
  subagentSessions?(): ReadonlySet<string>;
  ready?(): boolean;
  onRestored(): void;
}

const UNDONE_KEY = "flecten.undone-steps";
/** More chats or steps than this are forgotten, the oldest first. */
const KEPT_CHATS = 50;
const KEPT_STEPS = 200;

/** The steps each chat has undone, the last one at the end. */
function storedUndone(): [string, string[]][] {
  try {
    const stored: unknown = JSON.parse(globalThis.localStorage?.getItem(UNDONE_KEY) ?? "[]");
    if (!Array.isArray(stored)) return [];
    return stored.filter(
      (entry): entry is [string, string[]] =>
        Array.isArray(entry) && typeof entry[0] === "string" && Array.isArray(entry[1]),
    );
  } catch {
    return [];
  }
}

function files(count: number): string {
  return `${countLabel(count, "file")}`;
}

/** What a restore did, in one line. */
export function restoreMessage(result: AgentRestoreResult): string {
  const changed = result.restored.length + result.removed.length;
  const verb = result.target === "before" ? t("Undone") : t("Restored");
  if (changed === 0 && result.skipped.length === 0) return t("Files are already in this state");
  const skipped =
    result.skipped.length > 0 ? t(", skipped: {0}", [files(result.skipped.length)]) : "";
  return `${verb}: ${files(changed)}${skipped}`;
}

/** Undo, redo and restore of checkpoints, with an explicit choice for skipped files. */
export class Checkpoints {
  status = $state<"ready" | "loading" | "error">("ready");
  #refreshId = 0;
  #loadedFor: string | null = null;
  list = $state<AgentCheckpoint[]>([]);
  prompt = $state<RestorePrompt | null>(null);
  readonly #host: CheckpointHost;
  readonly #undone = new Map<string, string[]>(storedUndone());
  #generation = 0;
  #restoring = false;

  constructor(host: CheckpointHost) {
    this.#host = host;
  }

  reset(): void {
    this.#refreshId++;
    this.#loadedFor = null;
    this.status = "ready";
    this.list = [];
    this.prompt = null;
    this.#generation++;
    this.#restoring = false;
  }

  /** Its own steps, those of its Worker and those of its subagents. */
  #owns(step: AgentCheckpoint, sessionId: string): boolean {
    const by = step.sessionId;
    if (!by) return false;
    if (by === sessionId || by === `${sessionId}_worker`) return true;
    return this.#host.subagentSessions?.().has(by) ?? false;
  }

  /** Marks a step as undone, or as done again. */
  #mark(sessionId: string, id: string, undone: boolean): void {
    const rest = (this.#undone.get(sessionId) ?? []).filter((entry) => entry !== id);
    this.#undone.delete(sessionId);
    const steps = undone ? [...rest, id].slice(-KEPT_STEPS) : rest;
    if (steps.length > 0) this.#undone.set(sessionId, steps);
    try {
      const chats = [...this.#undone].slice(-KEPT_CHATS);
      globalThis.localStorage?.setItem(UNDONE_KEY, JSON.stringify(chats));
    } catch {
      // Without storage the position lasts as long as the window.
    }
  }

  #current(sessionId: string, generation: number): boolean {
    return (
      this.#generation === generation &&
      this.#host.sessionId() === sessionId &&
      this.#host.ready?.() !== false
    );
  }

  async refresh(): Promise<boolean> {
    // History covers the selected workspace. A task may be in a separate sandbox.
    const id = ++this.#refreshId;
    const sessionId = this.#host.sessionId();
    this.status = "loading";
    try {
      const response = await requestAgent<Response>(
        { type: "checkpoint.list", ...(sessionId ? { sessionId } : {}) },
        15_000,
      );
      if (id !== this.#refreshId) return false;
      if (sessionId !== this.#host.sessionId()) {
        this.reset();
        return false;
      }
      this.list = sessionId ? (response.checkpoints ?? []) : [];
      this.#loadedFor = sessionId;
      this.status = "ready";
      return true;
    } catch {
      if (id !== this.#refreshId) return false;
      if (this.#loadedFor !== this.#host.sessionId()) this.list = [];
      this.status = "error";
      return false;
    }
  }

  async restore(
    id: string,
    target: "before" | "after",
    options: {
      currentTaskOnly?: boolean;
      force?: boolean;
      includeProtected?: boolean;
      paths?: string[];
    } = {},
  ): Promise<void> {
    const sessionId = this.#host.sessionId();
    const generation = this.#generation;
    if (
      !sessionId ||
      !this.#current(sessionId, generation) ||
      this.#restoring ||
      this.status !== "ready" ||
      this.#loadedFor !== sessionId
    )
      return;
    const checkpoint = this.list.find((entry) => entry.id === id);
    if (
      !checkpoint ||
      (options.currentTaskOnly && (!this.#owns(checkpoint, sessionId) || !checkpoint.finalizedAt))
    )
      return;
    // The core checks the chat of a checkpoint itself only for the chat's own steps.
    const { currentTaskOnly, ...asked } = options;
    const own = currentTaskOnly && checkpoint.sessionId === sessionId;
    this.#restoring = true;
    try {
      const response = await requestAgent<Response>(
        {
          type: "checkpoint.restore",
          sessionId,
          id,
          target,
          ...asked,
          ...(currentTaskOnly ? { currentTaskOnly: own } : {}),
        },
        60_000,
      );
      if (!this.#current(sessionId, generation)) return;
      const result = response.restore;
      const changed = !result || result.restored.length + result.removed.length > 0;
      // A step that found everything in place already is passed too, or undo would stay on it.
      const done = changed || result.skipped.length === 0;
      if (done && checkpoint.finalizedAt && this.#owns(checkpoint, sessionId))
        this.#mark(sessionId, id, target === "before");
      this.#host.onRestored();
      await this.refresh();
      if (!this.#current(sessionId, generation)) return;
      if (result) this.#report(result, sessionId, options.currentTaskOnly ?? false);
      else toast.show(target === "before" ? t("Changes undone") : t("Changes restored"));
    } catch (error) {
      if (this.#current(sessionId, generation))
        toast.error(error instanceof Error ? error.message : String(error));
    } finally {
      if (generation === this.#generation) this.#restoring = false;
    }
  }

  dismiss(): void {
    this.prompt = null;
  }

  /** The dialog answer: overwrite files changed later and, if asked, settings and secrets. */
  async resolve(choice: { overwrite: boolean; includeProtected: boolean }): Promise<void> {
    const prompt = this.prompt;
    this.prompt = null;
    if (!prompt || !this.#current(prompt.sessionId, this.#generation)) return;
    const paths = [
      ...(choice.overwrite ? prompt.conflicts : []),
      ...(choice.includeProtected ? prompt.protectedPaths : []),
    ];
    if (paths.length === 0) return;
    const generation = this.#generation;
    if (this.status !== "ready" && !(await this.refresh())) return;
    if (!this.#current(prompt.sessionId, generation)) return;
    await this.restore(prompt.id, prompt.target, {
      currentTaskOnly: prompt.currentTaskOnly,
      paths,
      ...(choice.overwrite ? { force: true } : {}),
      ...(choice.includeProtected ? { includeProtected: true } : {}),
    });
  }

  undo(visible?: () => boolean): Promise<void> {
    return this.#step("before", visible);
  }

  redo(visible?: () => boolean): Promise<void> {
    return this.#step("after", visible);
  }

  async #step(target: "before" | "after", visible?: () => boolean): Promise<void> {
    const sessionId = this.#host.sessionId();
    const generation = this.#generation;
    const current = () =>
      !!sessionId && this.#current(sessionId, generation) && visible?.() !== false;
    if (!sessionId || !current() || this.#restoring || this.prompt || this.status === "loading")
      return;
    const undone = this.#undone.get(sessionId) ?? [];
    const redo = undone.at(-1);
    if (target === "after" && !redo) {
      toast.show(t("Nothing to retry"));
      return;
    }

    // Do not choose a target from a stale list, even if a failed refresh left it visible.
    const fresh = await this.refresh();
    if (!current()) return;
    if (!fresh || this.status !== "ready") {
      if (this.status === "error")
        toast.error(t("Could not load snapshots. Refresh history to try again."));
      return;
    }
    // The copy of what a rollback overwrote is not a step: only the history brings it back.
    const steps = this.list.filter(
      (entry) => this.#owns(entry, sessionId) && entry.tool !== "restore",
    );
    const checkpoint = steps.find(
      (entry) =>
        entry.finalizedAt && (target === "before" ? !undone.includes(entry.id) : entry.id === redo),
    );
    if (!checkpoint) {
      if (target === "after" && redo) this.#mark(sessionId, redo, false);
      toast.show(target === "before" ? t("Nothing to undo") : t("Nothing to retry"));
      return;
    }
    const passed =
      target === "before" &&
      steps.slice(0, steps.indexOf(checkpoint)).some((entry) => !entry.finalizedAt);
    await this.restore(checkpoint.id, target, { currentTaskOnly: true });
    if (passed && current())
      toast.show(t("A newer step has no ready snapshot and was left as it is."));
  }

  #report(result: AgentRestoreResult, sessionId: string, currentTaskOnly: boolean): void {
    const checkpoint = this.list.find((entry) => entry.id === result.id);
    const name = checkpoint?.command ?? checkpoint?.label;
    // Undo and redo pick the step themselves, so they say which one it was.
    const message = restoreMessage(result);
    toast.show(currentTaskOnly && name ? `${message} · ${name}` : message);
    const conflicts = result.skipped
      .filter((skip) => skip.reason === "conflict")
      .map((skip) => skip.path);
    const protectedPaths = result.skipped
      .filter((skip) => skip.reason === "protected")
      .map((skip) => skip.path);
    if (conflicts.length === 0 && protectedPaths.length === 0) return;
    this.prompt = {
      sessionId,
      currentTaskOnly,
      id: result.id,
      target: result.target,
      label: checkpoint?.command ?? checkpoint?.label ?? result.id,
      conflicts,
      protectedPaths,
    };
  }
}
