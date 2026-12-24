import { basename, join } from "node:path";
import { z } from "zod";
import {
  LinesContextSchema,
  LinesFeedbackSchema,
  LinesJournalEntrySchema,
  type LinesLine,
  type LinesLineState,
  LinesLineStateSchema,
  LinesMessageOriginSchema,
  LinesSayArgsSchema,
  LinesSayResultSchema,
  LinesTaskSchema,
  type LinesThread,
  LinesThreadSchema,
  LinesWatchSchema,
  linesSessionId,
} from "../../shared/lines";
import { localDate } from "../util/local-time";
import { day, Files, iso } from "./files";

const Entry = LinesJournalEntrySchema.extend({
  dedupeKey: z.string().optional(),
  threadId: z.string().optional(),
  watchId: z.string().optional(),
  text: z.string().optional(),
  context: LinesContextSchema.array().optional(),
  /** Paths of the images and files sent with this message. */
  attachments: z.string().array().optional(),
  notice: z.string().optional(),
  origin: LinesMessageOriginSchema.optional(),
  channel: z.string().optional(),
  /** What the person did in Flecten just before this message, as the model reads it. */
  actions: z.string().optional(),
  /** The line's emoji on this message of the person. */
  reaction: z.string().optional(),
  sentAt: z.number().optional(),
  says: z
    .array(
      z.object({
        id: z.string(),
        args: LinesSayArgsSchema,
        at: z.string().optional(),
        result: LinesSayResultSchema,
        feedback: LinesFeedbackSchema.optional(),
        feedbackLine: z.string().optional(),
      }),
    )
    .default([]),
  feedback: LinesFeedbackSchema.optional(),
  feedbackReason: z.string().optional(),
  background: z.boolean().default(true),
  due: z.string().optional(),
  costAt: z.string().optional(),
});
export type Journal = z.infer<typeof Entry>;
const Channels = z.object({
  paused: z.boolean().default(false),
  pausedWatches: z.array(z.string()).default([]),
  requested: z.array(z.string()).default([]),
  unread: z.number().default(0),
  awayMessages: z.number().default(0),
  proposals: LinesLineStateSchema.shape.proposals.default([]),
  schedule: z.record(z.string(), z.string()).default({}),
});
const Digest = LinesLineStateSchema.shape.digest.element.extend({ callId: z.string().optional() });
export const Watch = LinesWatchSchema.extend({
  failures: z.number().default(0),
  lastReportAt: z.string().optional(),
  pendingAt: z.string().optional(),
  eventBody: z.string().optional(),
});
export type WatchRecord = z.infer<typeof Watch>;
export const ThreadInput = LinesThreadSchema.omit({ createdAt: true, updatedAt: true });
/** A change to a thread: only `id` is required, and no default is filled in for what was not sent. */
export const ThreadPatch = ThreadInput.extend({
  notes: ThreadInput.shape.notes.unwrap(),
  blocked: ThreadInput.shape.blocked.unwrap(),
  blockedBy: ThreadInput.shape.blockedBy.unwrap(),
})
  .partial()
  .required({ id: true });
const NEW_THREAD = ["title", "description", "status", "waitingOn", "source"] as const;
export const isOpen = (thread: LinesThread) =>
  thread.status !== "done" && thread.status !== "cancelled";
export function compact(threads: LinesThread[]) {
  return (
    threads
      .map(
        (t) =>
          `- ${t.id}: ${t.title} (${t.status}, waiting on ${t.waitingOn ?? "nobody"}, due ${t.due ?? "none"}, blocked: ${t.blockedBy.join(", ") || t.blocked})`,
      )
      .join("\n") || "None."
  );
}

export class Ledger {
  readonly files;
  readonly sessionId;
  threads;
  tasks;
  watches;
  journal;
  channels;
  digest;
  current: Journal | undefined;
  scouts = new Map<string, { title: string; controller: AbortController }>();
  constructor(
    root: string,
    readonly line: LinesLine,
    readonly changed: () => void,
  ) {
    this.sessionId = linesSessionId(line.id);
    const files = new Files(join(root, line.id));
    this.files = files;
    this.threads = files.read("threads.json", LinesThreadSchema.array(), []);
    this.tasks = files.read("tasks.json", LinesTaskSchema.array(), []);
    this.watches = files.read("watches.json", Watch.array(), []);
    this.journal = files.keyed("journal.jsonl", Entry);
    this.channels = files.read("channels.json", Channels, Channels.parse({}));
    this.digest = files.read("digest.json", Digest.array(), []);
  }

  get open() {
    return this.threads.filter(isOpen);
  }
  entry(input: Omit<z.input<typeof Entry>, "id" | "at">) {
    const entry = Entry.parse({
      ...input,
      id: crypto.randomUUID(),
      at: iso(),
      reason: input.reason.slice(0, 300),
      ...(input.note ? { note: input.note.slice(0, 300) } : {}),
    });
    this.journal.push(entry);
    this.changed();
    return entry;
  }
  save(...keys: ("threads" | "tasks" | "watches" | "journal" | "channels" | "digest")[]) {
    this.changed();
    return Promise.all(
      keys.map((key) =>
        key === "journal"
          ? this.files.update("journal.jsonl", this.journal)
          : this.files.save(key + ".json", this[key]),
      ),
    );
  }
  thread(id: string) {
    const thread = this.threads.find((t) => t.id === id);
    if (!thread) throw new Error("Unknown thread: " + id);
    return thread;
  }

  async upsert(raw: unknown, person: boolean, checkQuote = true) {
    const patch = ThreadPatch.parse(raw);
    const previous = this.threads.find((t) => t.id === patch.id);
    const missing = previous ? [] : NEW_THREAD.filter((key) => patch[key] === undefined);
    if (missing.length) throw new Error(`A new thread needs ${missing.join(", ")}.`);
    const data = ThreadInput.parse({ ...previous, ...patch });
    // An empty date clears it: a null would not reach this far.
    if (!data.due) delete data.due;
    if (!data.wakeAt) delete data.wakeAt;
    const { id, source } = data;
    if (
      !id
        .split("-")
        .every(
          (part) =>
            part.length > 0 &&
            [...part].every((c) => "abcdefghijklmnopqrstuvwxyz0123456789".includes(c)),
        )
    )
      throw new Error("Use lowercase words joined by hyphens for id.");
    const seen = new Set<string>();
    const visit = (key: string) => {
      if (key === id) throw new Error("A thread cannot block itself, even indirectly.");
      if (seen.has(key)) return;
      seen.add(key);
      this.thread(key).blockedBy.forEach(visit);
    };
    data.blockedBy.forEach(visit);
    const cited = source.kind === "message" || source.kind === "say";
    if (checkQuote && cited && !Bun.deepEquals(source, previous?.source)) {
      const matches = this.journal.some((e) =>
        source.kind === "message"
          ? e.origin && e.text?.includes(source.quote)
          : e.says.some((s) => s.args.text.includes(source.quote)),
      );
      if (!source.quote || !matches)
        throw new Error("The quote is not in the conversation. Copy the exact words.");
    }
    const next = { ...data, createdAt: previous?.createdAt ?? iso(), updatedAt: iso() };
    if (previous) this.threads[this.threads.indexOf(previous)] = next;
    else {
      this.threads.push(next);
      if (person && (source.kind === "task" || source.kind === "message"))
        this.channels.requested.push(id);
    }
    await this.save("threads", "channels");
    return next;
  }

  async close(id: string, status: "done" | "cancelled", reason: string) {
    const thread = this.thread(id);
    thread.status = status;
    thread.updatedAt = iso();
    thread.notes = (thread.notes + "\n- " + localDate() + ": " + reason).slice(-6000);
    await this.save("threads");
  }

  async archive() {
    const expired = this.threads.filter(
      (t) => !isOpen(t) && Date.now() - Date.parse(t.updatedAt) > 7 * day,
    );
    if (!expired.length) return;
    const name = "threads-archive.jsonl";
    await this.files.log(name, [...this.files.rows(name, LinesThreadSchema), ...expired]);
    this.threads = this.threads.filter((t) => !expired.includes(t));
    this.channels.requested = this.channels.requested.filter(
      (id) => !expired.some((t) => t.id === id),
    );
    await this.save("threads", "channels");
  }

  private activity(): [LinesLineState["activity"], string | null] {
    if (this.current) return ["thinking", this.current.background ? "Thinking" : "Answering you"];
    const waiting = this.tasks.find(
      (t) => t.state === "waiting_answer" || t.state === "waiting_approval",
    );
    if (waiting) return ["waiting", "Waiting for your answer in " + basename(waiting.project)];
    const pending = this.open.find((t) => t.waitingOn === "person");
    if (pending) return ["waiting", "Waiting for you: " + pending.title];
    const working = [
      ...[...this.scouts.values()].map((s) => "Checking " + s.title),
      ...this.tasks
        .filter((t) => t.state === "running")
        .map((t) => "Working in " + basename(t.project) + ": " + t.title),
    ];
    if (working.length) {
      const extra = working.length > 1 ? " and " + (working.length - 1) + " more" : "";
      return ["working", working[0]?.slice(0, 120 - extra.length) + extra];
    }
    const blocked =
      this.tasks.find((t) => t.state === "failed" && this.open.some((o) => o.id === t.threadId)) ??
      this.watches.find((w) => w.failures >= 3);
    return blocked ? ["blocked", "Blocked: " + blocked.title] : ["idle", null];
  }

  state(paused: boolean): LinesLineState {
    const [activity, doing] = this.activity();
    const { unread, proposals } = this.channels;
    return LinesLineStateSchema.parse({
      line: this.line,
      sessionId: this.sessionId,
      paused: paused || this.channels.paused,
      unread,
      activity,
      doing: doing?.slice(0, 120) ?? null,
      tasks: this.tasks,
      threads: this.threads,
      watches: this.watches,
      journal: this.journal
        .slice(-200)
        .reverse()
        .flatMap((entry) => {
          const calls = entry.says.filter((s) => s.result.delivered);
          const undo = entry.undo ? { op: entry.undo.op, data: null } : undefined;
          if (calls.length < 2) return [{ ...entry, undo }];
          return calls.map((s, i) => ({
            ...entry,
            undo,
            id: i ? entry.id + ":" + s.id : entry.id,
            toolCallId: s.id,
          }));
        })
        .slice(0, 200),
      reactions: Object.fromEntries(
        this.journal.flatMap((e) => (e.reaction ? [[e.id, e.reaction]] : [])),
      ),
      digest: this.digest,
      proposals,
    });
  }
}
