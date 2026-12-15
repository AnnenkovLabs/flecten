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
  ready?(): boolean;
  onRestored(): void;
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
  #lastUndo: { sessionId: string; id: string } | null = null;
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
    this.#lastUndo = null;
    this.#generation++;
    this.#restoring = false;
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
      (options.currentTaskOnly && (checkpoint.sessionId !== sessionId || !checkpoint.finalizedAt))
    )
      return;
    this.#restoring = true;
    try {
      const response = await requestAgent<Response>(
        { type: "checkpoint.restore", sessionId, id, target, ...options },
        60_000,
      );
      if (!this.#current(sessionId, generation)) return;
      const result = response.restore;
      const changed = !result || result.restored.length + result.removed.length > 0;
      this.#lastUndo =
        target === "before" &&
        changed &&
        checkpoint.finalizedAt &&
        checkpoint.sessionId === sessionId
          ? { sessionId, id }
          : null;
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
    const redo = this.#lastUndo;
    if (target === "after" && redo?.sessionId !== sessionId) {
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
    const checkpoint = this.list.find(
      (entry) =>
        entry.finalizedAt &&
        entry.sessionId === sessionId &&
        (target === "before" || entry.id === redo?.id),
    );
    if (!checkpoint) {
      if (target === "after") this.#lastUndo = null;
      toast.show(target === "before" ? t("Nothing to undo") : t("Nothing to retry"));
      return;
    }
    await this.restore(checkpoint.id, target, { currentTaskOnly: true });
  }

  #report(result: AgentRestoreResult, sessionId: string, currentTaskOnly: boolean): void {
    toast.show(restoreMessage(result));
    const conflicts = result.skipped
      .filter((skip) => skip.reason === "conflict")
      .map((skip) => skip.path);
    const protectedPaths = result.skipped
      .filter((skip) => skip.reason === "protected")
      .map((skip) => skip.path);
    if (conflicts.length === 0 && protectedPaths.length === 0) return;
    const checkpoint = this.list.find((entry) => entry.id === result.id);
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
