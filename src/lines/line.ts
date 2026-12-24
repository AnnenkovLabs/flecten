import { z } from "zod";
import digest from "../../prompts/lines/digest.md" with { type: "text" };
import firstRun from "../../prompts/lines/first-run.md" with { type: "text" };
import githubConflict from "../../prompts/lines/github-conflict.md" with { type: "text" };
import githubIssue from "../../prompts/lines/github-issue.md" with { type: "text" };
import githubTriage from "../../prompts/lines/github-triage.md" with { type: "text" };
import stale from "../../prompts/lines/stale.md" with { type: "text" };
import wake from "../../prompts/lines/wake.md" with { type: "text" };
import {
  type LinesJournalEntry,
  LinesJournalKindSchema,
  type LinesLine,
  type LinesTask,
  LinesTaskSchema,
  LinesTrustSchema,
} from "../../shared/lines";
import { localDate, localDateTime } from "../util/local-time";
import { deliverOnReturn } from "./delivery";
import { day, localTimestamp } from "./files";
import { Pending } from "./inbox";
import { compact, type Journal, Ledger } from "./ledger";
import { Memory, render } from "./memory";
import { checkGate } from "./model";
import type { LinesRuntime } from "./runtime";
import { Snoozes } from "./snoozes";
import { Tasks } from "./tasks";
import { Voice } from "./voice";
import { Watches } from "./watches";

export const WakeEvent = z.object({
  kind: LinesJournalKindSchema,
  pending: Pending.optional(),
  resolved: z.string().optional(),
  /** A plain sentence on what a command waiting for approval does. */
  explained: z.object({ callId: z.string(), text: z.string() }).optional(),
  /** The task's own title, for the person. */
  title: z.string().optional(),
  source: z.string(),
  threadId: z.string().optional(),
  trust: LinesTrustSchema,
  body: z.string(),
  dedupeKey: z.string(),
  project: z.string().optional(),
  sessionId: z.string().optional(),
  state: LinesTaskSchema.shape.state.optional(),
  reason: z.string().optional(),
  /** A GitHub wake with its own prompt; `vars` fill the placeholders beyond the common ones. */
  template: z.enum(["issue", "triage", "conflict"]).optional(),
  vars: z.record(z.string(), z.string()).optional(),
  /** False skips the gate for an event that has no thread. */
  gate: z.boolean().optional(),
});
type Wake = z.infer<typeof WakeEvent>;
/** The task states that wake a line, as the person reads them in the activity. */
const TASK_ACTS: Partial<Record<LinesTask["state"], LinesJournalEntry["act"]>> = {
  finished: "task.finished",
  failed: "task.failed",
  interrupted: "task.interrupted",
  waiting_approval: "task.asked",
  waiting_answer: "task.asked",
};

export class Line {
  readonly book;
  readonly tasks;
  readonly snoozes;
  readonly memory;
  readonly voice;
  readonly watches;
  readonly controller = new AbortController();
  readonly signal = this.controller.signal;
  constructor(
    readonly home: LinesRuntime,
    config: LinesLine,
  ) {
    this.book = new Ledger(home.options.cwd, config, home.changed);
    this.memory = new Memory(this.book, home.options.atlas.space("personal"), () =>
      home.lines.map((l) => l.book.line),
    );
    this.snoozes = new Snoozes(this);
    this.voice = new Voice(this);
    this.watches = new Watches(this);
    this.tasks = new Tasks(
      this.book,
      () => home.lines.map((l) => l.book),
      () => this.watches.pause(false),
      (project, from, to) => home.github.progress.move(project, from, to),
    );
  }

  get paused() {
    return this.home.paused || this.book.channels.paused || !this.home.settings.enabled;
  }
  get resting() {
    return (
      this.home.presence.value.state === "away" || this.home.presence.quiet(this.home.settings)
    );
  }

  async init() {
    await this.memory.create();
    await this.book.save("threads", "tasks", "watches", "journal", "channels", "digest");
  }

  async greet() {
    const { book } = this;
    if (this.paused || book.current || book.journal.some((e) => e.origin || e.kind === "first_run"))
      return;
    if (
      (await this.home.options.logs.read(book.sessionId)).some((e) => e.type === "session.started")
    )
      return;
    if (book.current || book.journal.some((e) => e.origin)) return;
    return this.internal("first_run", "first run", firstRun.trim());
  }

  internal(kind: Journal["kind"], reason: string, prompt: string, due?: number) {
    const entry = this.book.entry({
      kind,
      source: "system",
      reason,
      decision: "woke",
      excerpt: prompt.slice(0, 300),
    });
    return this.voice.run(entry, { type: "run", prompt, internal: true }, due);
  }

  async event(event: Wake, due?: number, entry?: Journal) {
    const { book, home } = this;
    const { kind, source, threadId, dedupeKey, body, trust } = event;
    if (book.journal.some((e) => e.dedupeKey === dedupeKey && Date.now() - Date.parse(e.at) < day))
      return;
    const thread = book.open.find((t) => t.id === threadId);
    const record =
      entry ?? book.entry({ kind, source, reason: event.reason ?? kind, decision: "woke" });
    Object.assign(record, { dedupeKey, threadId, excerpt: body.slice(0, 300) });
    if (event.state) record.act = TASK_ACTS[event.state];
    if (event.title) record.title = event.title;
    if (event.state || kind === "incident") record.project = event.project;
    if (event.reason === "thread due") record.due = thread?.due;
    const bypass = !!thread || kind === "reconcile" || event.gate === false;
    const skip = this.paused ? "paused" : null;
    if (skip) {
      record.reason = skip;
      record.decision = "skipped";
    } else if (!bypass) {
      const gate = await checkGate(this, record, body);
      record.gateReason = gate.reason;
      if (!gate.act) {
        record.reason = gate.reason;
        record.decision = "skipped";
      }
    }
    await book.save("journal");
    if (record.decision === "skipped") return;
    const prompt =
      kind === "stale"
        ? render(stale, { time: localDateTime(), threads: body })
        : render(
            event.template === "issue"
              ? githubIssue
              : event.template === "triage"
                ? githubTriage
                : event.template === "conflict"
                  ? githubConflict
                  : wake,
            {
              ...event.vars,
              reason: event.reason ?? record.reason,
              from: source,
              trust,
              time: localDateTime(),
              presence: home.presence.describe(),
              thread: thread ? `- Thread: ${thread.id} "${thread.title}"` : "",
              body,
            },
          );
    await this.voice.run(record, { type: "run", internal: true, prompt }, due);
  }

  async digest(due?: number) {
    const { book } = this;
    if (this.paused) return;
    const items = book.digest.splice(0);
    const soon = book.open.filter(
      (t) =>
        t.due &&
        localTimestamp(t.due) >= Date.now() &&
        localTimestamp(t.due) <= Date.now() + 7 * day,
    );
    if (!items.length && !soon.length) return;
    const body = items
      .map(
        (item) => "- " + localDateTime(Date.parse(item.at)) + " " + item.source + ": " + item.text,
      )
      .join("\n");
    await book.save("digest");
    await this.internal(
      "digest",
      "digest",
      render(digest, {
        time: localDateTime(),
        items: body + "\n\n## Open threads\n" + compact(book.open),
      }),
      due,
    );
  }

  async tick(now: number, daily: boolean) {
    const { home, book } = this;
    if (daily) await Promise.all([book.archive(), this.watches.clean()]);
    if (this.paused) return;
    await this.snoozes.fire(now);
    if (!this.resting && book.digest.some((item) => item.callId)) await deliverOnReturn(this);
    const date = localDate(now);
    const schedule = book.channels.schedule;
    const once = (key: string, time: string, job: (due: number) => Promise<void>) => {
      const due = Date.parse(date + "T" + time);
      if (schedule[key] === date || !(due <= now)) return;
      schedule[key] = date;
      home.background(job(due));
    };
    for (const thread of book.open) {
      if (
        thread.waitingOn === "lines" &&
        thread.due &&
        localTimestamp(thread.due) <= now &&
        !book.journal.some(
          (e) => e.threadId === thread.id && e.due === thread.due && e.decision !== "skipped",
        )
      ) {
        home.background(
          this.event(
            {
              kind: "thread",
              source: thread.title,
              reason: "thread due",
              trust: "peer",
              dedupeKey: "due:" + thread.id + ":" + thread.due,
              threadId: thread.id,
              body: thread.description + "\n" + thread.notes,
            },
            localTimestamp(thread.due),
          ),
        );
      }
      if (thread.wakeAt && localTimestamp(thread.wakeAt) <= now) {
        const at = thread.wakeAt;
        delete thread.wakeAt;
        home.background(
          this.event(
            {
              kind: "thread",
              source: thread.title,
              reason: "thread check",
              trust: "peer",
              dedupeKey: "check:" + thread.id + ":" + at,
              threadId: thread.id,
              body: thread.description + "\n" + thread.notes,
            },
            localTimestamp(at),
          ),
        );
        await book.save("threads");
      }
    }
    if (home.settings.digestTime)
      once("digest", home.settings.digestTime, (due) => this.digest(due));
    once("reconcile", "03:30", (due) => this.watches.reconcile(due));
    if (!this.resting)
      once("stale", "15:00", async (due) => {
        const old = book.open
          .filter((t) => now - Date.parse(t.updatedAt) >= 3 * day)
          .sort((a, b) => Date.parse(a.updatedAt) - Date.parse(b.updatedAt));
        if (old.length)
          await this.event(
            {
              kind: "stale",
              source: "system",
              trust: "peer",
              dedupeKey: "stale:" + date,
              body: compact(old),
            },
            due,
          );
      });
    await this.watches.tick(now);
    await book.save("channels");
  }

  async stop(removed = false) {
    this.controller.abort();
    const { pool } = this.home.options;
    if (this.book.current)
      await pool.send({ type: "stop", sessionId: this.book.sessionId, mode: "force" });
    await this.voice.settled();
    if (removed) await this.tasks.stopAll(AbortSignal.timeout(20000));
    await this.book.files.settled();
  }
}
