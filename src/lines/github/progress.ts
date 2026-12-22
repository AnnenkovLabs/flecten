import {
  isTaskProgressSettled,
  projectTaskProgress,
  type TaskProgress,
  TaskProgressSchema,
} from "../../../shared/task-progress";
import type { GitHub } from "./github";
import { blank, threadKey } from "./store";

const ATTENTION: Record<string, string> = {
  approval: "Waiting for approval",
  question: "Waiting for an answer",
  retrying: "Retrying",
  check_failed: "A check failed",
  failing: "Something keeps failing",
  looping: "Going in circles",
  repairing: "Repairing",
  revising: "Revising",
};
const CELLS = 20;

/** The block under the line's reply. Every number comes from Flecten's own task progress. */
export function renderBlock(title: string, line: string, progress: TaskProgress, now: number) {
  const view = projectTaskProgress(progress, now);
  const filled = Math.round(view.percent / 5);
  const bar = "█".repeat(filled) + "░".repeat(CELLS - filled);
  const reason = progress.attention ? ATTENTION[progress.attention.kind] : undefined;
  const count = progress.detail?.total
    ? ` (${progress.detail.done} of ${progress.detail.total})`
    : "";
  const label =
    progress.status === "complete"
      ? ""
      : progress.status === "unverified"
        ? "Not verified"
        : progress.status === "stopped" || progress.status === "failed"
          ? [progress.status === "stopped" ? "Stopped" : "Failed", reason]
              .filter(Boolean)
              .join(" · ")
          : (reason ?? (progress.step ? progress.step + count : ""));
  const eta =
    view.eta && !isTaskProgressSettled(progress)
      ? `about ${Math.max(1, Math.ceil(view.eta.highMs / 60000))} min left`
      : "";
  const mark = progress.status === "complete" ? "✓ " : "";
  return [
    `${mark}${title} · ${line}`,
    `[${bar}] ${view.percent}%  ${[label, eta].filter(Boolean).join(" · ")}`.trimEnd(),
  ].join("\n");
}

interface Shown {
  at: number;
  percent: number;
  label: string;
}

/** Keeps the progress block of the line's comment current while a delegated task runs. */
export class Progress {
  private highest = new Map<string, number>();
  private shown = new Map<string, Shown>();
  constructor(private gh: GitHub) {}

  async update(project: string, sessionId: string, raw: unknown) {
    const store = this.gh.app.store.data;
    const bind = store.binds[`${project}/${sessionId}`];
    const parsed = TaskProgressSchema.safeParse(raw);
    if (!bind || !parsed.success) return;
    const progress = parsed.data;
    const id = `${project}/${sessionId}/${progress.taskId}`;
    if ((this.highest.get(id) ?? -1) >= progress.revision) return;
    this.highest.set(id, progress.revision);
    const line = this.gh.home.find(bind.lineId);
    const title = line.book.tasks.find((t) => t.sessionId === sessionId)?.title ?? "Task";
    const now = Date.now();
    const key = threadKey(bind.repo, bind.number);
    store.comments[key] ??= blank(bind.lineId);
    const record = store.comments[key] ?? blank(bind.lineId);
    record.block = renderBlock(title, line.book.line.name, progress, now);
    record.settled = isTaskProgressSettled(progress);
    record.updatedAt = now;
    const view = projectTaskProgress(progress, now);
    const label = (progress.attention?.kind ?? "") + progress.status + (progress.step ?? "");
    const last = this.shown.get(key);
    const moved = !last || Math.abs(view.percent - last.percent) >= 5 || label !== last.label;
    if (!record.settled && (!moved || (last && now - last.at < 20_000))) return;
    this.shown.set(key, { at: now, percent: view.percent, label });
    await this.gh.comments.refresh(bind.repo, bind.number).catch(() => undefined);
  }

  /** A queued task got its real session when it started: its bind follows it. */
  async move(project: string, from: string, to: string) {
    const { binds } = this.gh.app.store.data;
    const bind = binds[`${project}/${from}`];
    if (!bind) return;
    delete binds[`${project}/${from}`];
    binds[`${project}/${to}`] = bind;
    await this.gh.app.store.save();
  }

  /** A task delegated for this thread starts a fresh bar. */
  async bind(project: string, sessionId: string, repo: string, number: number, lineId: string) {
    const { binds, comments } = this.gh.app.store.data;
    binds[`${project}/${sessionId}`] = { repo, number, lineId };
    const record = comments[threadKey(repo, number)];
    if (record)
      Object.assign(record, { block: "", settled: false, wrapped: false, updatedAt: Date.now() });
    this.shown.delete(threadKey(repo, number));
    await this.gh.app.store.save();
  }
}
