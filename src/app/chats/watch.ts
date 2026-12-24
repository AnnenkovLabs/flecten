import type { PendingQuestion } from "../../../shared/question";
import type { HarnessConfig } from "../../config/schema";
import type { Event, PendingApprovalView, RunResult } from "../../core/types";
import type { SessionPool } from "../session-pool";
import type { SessionStorage } from "../session-storage";
import type { ChatLink, ChatLinks } from "./links";
import { wakeMessage } from "./report";
import { startRun } from "./started";

export interface WatchDeps {
  cwd: string;
  pool: Pick<SessionPool, "send" | "subscribe" | "busy" | "activity" | "publish" | "flush">;
  logs: Pick<SessionStorage, "read">;
  config(): HarnessConfig;
}

type Waiting = {
  approvals: Map<string, PendingApprovalView>;
  questions: Map<string, PendingQuestion>;
};

const open = (link: ChatLink) => link.state === "working" || link.state === "asking";

/** Follows the pool: what every chat waits for, when a led chat is done, and who to wake. */
export class ChatWatch {
  readonly #waiting = new Map<string, Waiting>();
  /** Led chats whose run finished, with its stop reason, until they are idle. */
  readonly #settling = new Map<string, RunResult["stopReason"]>();
  /** Leaders being woken right now; their own events must not trigger another attempt. */
  readonly #waking = new Set<string>();
  readonly #unsubscribe: () => void;
  #delivery: Promise<void> = Promise.resolve();
  #closed = false;

  constructor(
    private readonly deps: WatchDeps,
    private readonly links: ChatLinks,
  ) {
    this.#unsubscribe = deps.pool.subscribe((event) => this.#note(event));
  }

  questions(chat: string): PendingQuestion[] {
    return [...(this.#waiting.get(chat)?.questions.values() ?? [])];
  }

  /** A run is announced as finished before its last message is on disk. */
  async read(chat: string) {
    // A failed write was already reported to that chat; what did reach the disk still counts.
    await this.deps.pool.flush(chat).catch(() => undefined);
    return this.deps.logs.read(chat);
  }

  approvals(chat: string): PendingApprovalView[] {
    return [...(this.#waiting.get(chat)?.approvals.values() ?? [])];
  }

  #report(chat: string, error: unknown) {
    if (this.#closed) return;
    this.deps.pool.publish({
      type: "error",
      sessionId: chat,
      code: "chats_failed",
      message: String(error),
    });
  }

  #note(event: Event) {
    const { sessionId } = event;
    if (!sessionId || this.#closed) return;
    const leaf = event.type === "worker.event" ? event.event : event;
    const waiting = this.#waiting.get(sessionId) ?? { approvals: new Map(), questions: new Map() };
    if (leaf.type === "approval.requested") {
      waiting.approvals.set(leaf.approval.id, leaf.approval);
      this.#waiting.set(sessionId, waiting);
    } else if (leaf.type === "approval.resolved") waiting.approvals.delete(leaf.id);
    else if (leaf.type === "question.requested") {
      waiting.questions.set(leaf.question.id, leaf.question);
      this.#waiting.set(sessionId, waiting);
      void this.#asked(sessionId, leaf.question.id).catch((error) =>
        this.#report(sessionId, error),
      );
    } else if (leaf.type === "question.resolved") {
      waiting.questions.delete(leaf.resolution.id);
      if (!waiting.questions.size)
        void this.links
          .update(sessionId, (link) =>
            link.state === "asking" ? { state: "working", news: undefined } : {},
          )
          .catch((error) => this.#report(sessionId, error));
    } else if (leaf.type === "session.started") {
      // Any new run of a led chat is new work to report, whoever wrote to it.
      void this.links
        .update(sessionId, (link) =>
          open(link) ? {} : { state: "working", delivered: false, news: undefined },
        )
        .catch((error) => this.#report(sessionId, error));
    } else if (leaf.type === "session.finished")
      this.#settling.set(sessionId, leaf.result.stopReason);
    if (
      event.type === "session.state" ||
      leaf.type === "session.finished" ||
      leaf.type === "job.finished"
    ) {
      const timer = setImmediate(() => {
        void this.#settle(sessionId)
          .then(() => this.#wake(sessionId, leaf.type === "session.finished"))
          .catch((error) => this.#report(sessionId, error));
      });
      timer.unref();
    }
  }

  async #asked(chat: string, question: string) {
    await this.links.update(chat, (link) =>
      open(link) && !link.questionIds.includes(question)
        ? { state: "asking", delivered: false, news: undefined }
        : {},
    );
    await this.deliver();
  }

  async #settle(chat: string) {
    const reason = this.#settling.get(chat);
    if (!reason || this.#closed || this.deps.pool.busy(chat)) return;
    const activity = this.deps.pool.activity().find((entry) => entry.sessionId === chat);
    // Queued messages run on by themselves only after a run that ended well.
    const queued = (reason === "done" || reason === "end") && (activity?.queue ?? 0) > 0;
    if (queued || (activity?.jobs ?? 0) > 0) return;
    this.#settling.delete(chat);
    const state =
      reason === "stopped"
        ? "stopped"
        : reason === "done" || reason === "end"
          ? "finished"
          : "failed";
    await this.links.update(chat, (link) =>
      open(link) ? { state, delivered: false, news: undefined } : {},
    );
  }

  /** Retries after any finished run; a leader's state change covers its compaction after a run. */
  async #wake(sessionId: string, finished: boolean) {
    if (this.#waking.has(sessionId)) return;
    if (!finished && !(await this.links.list()).some((link) => link.leader === sessionId)) return;
    await this.deliver();
  }

  deliver(): Promise<void> {
    const next = this.#delivery.then(() => this.#deliver());
    this.#delivery = next.catch(() => undefined);
    return next;
  }

  async #deliver() {
    // A leader on another computer asks for its news itself.
    const due = (await this.links.list()).filter(
      (link) => !link.delivered && link.state !== "working" && !link.away,
    );
    for (const leader of new Set(due.map((link) => link.leader))) {
      if (this.#closed || this.deps.pool.busy(leader)) continue;
      const news = await Promise.all(
        due
          .filter((link) => link.leader === leader)
          .map(async (link) => ({
            link,
            events: await this.read(link.chat),
            questions: this.questions(link.chat),
          })),
      );
      const working = (await this.links.list()).filter(
        (link) => link.leader === leader && link.state === "working",
      );
      const prompt = await wakeMessage(this.deps.cwd, this.deps.config(), news, working);
      this.#waking.add(leader);
      try {
        await startRun(this.deps.pool, {
          type: "run",
          sessionId: leader,
          prompt,
          internal: true,
        });
        for (const { link, questions } of news)
          await this.links.update(link.chat, (current) =>
            current.state === link.state
              ? {
                  delivered: true,
                  questionIds: [
                    ...new Set([...current.questionIds, ...questions.map(({ id }) => id)]),
                  ],
                }
              : {},
          );
      } catch {
        // Busy or at the task limit: it stays undelivered until the next finished run.
      } finally {
        this.#waking.delete(leader);
      }
    }
  }

  /** The leader was stopped, or stopped these chats itself: none of them may wake it. */
  async stop(chats: readonly ChatLink[]) {
    for (const { chat } of chats) {
      this.#settling.delete(chat);
      await this.links.update(chat, (link) => ({
        delivered: true,
        news: undefined,
        ...(open(link) ? { state: "stopped" } : {}),
      }));
      const active = this.deps.pool.activity().find((entry) => entry.sessionId === chat);
      if (this.deps.pool.busy(chat) || active?.jobs || active?.queue)
        await this.deps.pool.send({ type: "stop", sessionId: chat });
    }
  }

  /** After a restart nothing runs what was running; only auto-resume may wake a leader for it. */
  async recover(allowed: boolean) {
    for (const link of await this.links.list()) {
      if (!open(link) || this.deps.pool.busy(link.chat)) continue;
      // A leader elsewhere decides itself, so it always gets to hear of it.
      await this.links.update(link.chat, () => ({
        state: "interrupted",
        delivered: !allowed && !link.away,
        news: undefined,
      }));
    }
    if (allowed) await this.deliver();
  }

  forget(chat: string) {
    this.#waiting.delete(chat);
    this.#settling.delete(chat);
    return this.links.forget(chat);
  }

  async dispose() {
    this.#closed = true;
    this.#unsubscribe();
    await this.links.settled();
  }
}
