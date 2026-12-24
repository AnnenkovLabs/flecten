import { rm } from "node:fs/promises";
import { z } from "zod";
import {
  LINES_FIRST_ID,
  type LinesDevice,
  LinesDeviceSchema,
  LinesLinePatchSchema,
  LinesLineSchema,
  LinesSettingsPatchSchema,
  LinesSettingsSchema,
  type LinesState,
  LinesStateSchema,
  type LinesTask,
} from "../../shared/lines";
import type { LinesActionBatch } from "../../shared/lines-activity";
import type { SessionPool } from "../app/session-pool";
import type { SessionStorage } from "../app/session-storage";
import type { Atlas } from "../atlas/atlas";
import type { HarnessConfig } from "../config/schema";
import type { SessionOptions } from "../core/session/session";
import type { Event } from "../core/types";
import type { ModuleCatalog } from "../modules/catalog";
import type { ModelProvider } from "../providers/types";
import { localDate } from "../util/local-time";
import { Mutex } from "../util/mutex";
import { redact } from "../util/redact";
import { Awareness, wakeOnError } from "./awareness";
import { deliverOnReturn } from "./delivery";
import { Files, identifier, iso, minute } from "./files";
import { GitHub } from "./github/github";
import { type Approval, Inbox, type Pending } from "./inbox";
import { Line, WakeEvent } from "./line";
import { Plugins } from "./plugins";
import { Presence } from "./presence";
import { inScope } from "./tasks";
import { creation, install, lineFields, templates } from "./templates";

function patchFields<T extends object>(schema: z.ZodType<T>, raw: unknown) {
  const patch = schema.parse(raw);
  for (const key of Object.keys(patch))
    if (!Object.hasOwn(raw as object, key)) Reflect.deleteProperty(patch, key);
  return patch;
}

export interface Options {
  cwd: string;
  atlas: Atlas;
  pool: SessionPool;
  logs: SessionStorage;
  config: () => HarnessConfig;
  sessionOptions: (id: string) => SessionOptions;
  catalog: ModuleCatalog;
  provider?: ModelProvider | undefined;
  change: (settings: LinesState["settings"]) => Promise<void>;
}
export class LinesRuntime {
  readonly inbox = new Inbox(this);
  readonly files;
  readonly presence;
  readonly plugins;
  readonly github;
  readonly awareness = new Awareness();
  lines: Line[] = [];
  paused = false;
  private schedule: ReturnType<typeof setInterval> | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private ongoing = new Set<Promise<unknown>>();
  private updates = new Mutex();
  private lastDay = localDate();
  private stopped = false;
  emit: (state: LinesState) => void = () => {};
  push: (line: { id: string; name: string }, text: string) => void = () => {};
  /** Goes to the diagnostics log only; a published error would reach the person's screen. */
  record: (event: Event) => void = () => {};

  constructor(readonly options: Options) {
    this.files = new Files(options.cwd);
    this.presence = new Presence(this.files);
    this.plugins = new Plugins(this);
    this.github = new GitHub(this);
  }

  get settings() {
    return LinesSettingsSchema.parse(this.options.config().lines ?? {});
  }
  get first(): Line {
    const first = this.lines[0];
    if (!first) throw new Error("At least one line is required.");
    return first;
  }
  find(id: unknown) {
    const line = this.lines.find((l) => l.book.line.id === id);
    if (!line) throw new Error("Unknown line.");
    return line;
  }
  bySession(id?: string) {
    if (!id) return this.first;
    const line = this.lines.find((l) => l.book.sessionId === id);
    if (!line) throw new Error("Choose a Lines conversation.");
    return line;
  }
  background(job: Promise<unknown>) {
    this.ongoing.add(job);
    void job
      .catch((error) => {
        if (!this.stopped)
          this.options.pool.publish({
            type: "error",
            code: "run_failed",
            message: redact(String(error)),
          });
      })
      .finally(() => this.ongoing.delete(job));
  }
  changed = () => {
    if (this.stopped) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.emit(this.state()), 300);
    this.timer.unref();
  };

  state(): LinesState {
    const { settings, paused, presence } = this;
    const inbox = this.inbox.list();
    const state = LinesStateSchema.parse({
      inbox,
      templates,
      settings,
      paused,
      lines: this.lines.map((l) => l.book.state(paused)),
      rhythm: presence.rhythm,
      presence: presence.value,
      plugins: this.plugins.state(),
    });
    return Object.assign(state, {
      inbox,
      templates,
      snoozes: this.lines.flatMap((l) =>
        l.snoozes.items.map(({ toolCallId, until }) => ({
          lineId: l.book.line.id,
          toolCallId,
          until,
        })),
      ),
    });
  }

  async init() {
    const fallback = LinesLineSchema.parse({ id: LINES_FIRST_ID, name: "Lines", createdAt: iso() });
    const configs = this.files.read("lines.json", LinesLineSchema.array().min(1), [fallback]);
    this.paused = this.files.read("paused.json", z.object({ paused: z.boolean() }), {
      paused: false,
    }).paused;
    this.lines = configs.map((config) => new Line(this, config));
    await this.files.save("lines.json", configs);
    await this.presence.learn();
    for (const line of this.lines) await line.init();
    await this.plugins.sync();
    await this.github.init();
    return this;
  }

  /** Queued tasks start once their computer is online; a slow one holds up only its own line. */
  private async startQueued() {
    await Promise.all(
      this.lines.filter((l) => !l.paused).map((l) => l.tasks.startQueued(l.signal)),
    );
  }

  /** Requests waiting on the person are read from the tasks' own state, so a restart loses none. */
  private async rebuildInbox() {
    for (const line of this.lines)
      for (const { task, request } of await line.tasks.pending(AbortSignal.timeout(60_000)))
        this.inbox.add(line, request, task);
  }

  start() {
    this.background(this.rebuildInbox());
    this.background(this.startQueued());
    this.github.start();
    for (const line of this.lines) this.background(line.greet());
    this.schedule = setInterval(() => this.background(this.tick()), minute);
    this.schedule.unref();
  }

  async tick() {
    const now = Date.now();
    const daily = this.lastDay !== localDate(now);
    this.lastDay = localDate(now);
    if (daily) await this.presence.learn();
    else {
      this.presence.refresh();
      await this.presence.save();
    }
    await this.plugins.sync();
    for (const line of this.lines) await line.tick(now, daily);
    this.changed();
  }

  async activity(device: LinesDevice, written = false) {
    const { returned, digest } = await this.presence.record(device, written);
    this.changed();
    for (const line of this.lines)
      await line.snoozes.fire(Date.now(), device === "desktop", digest);
    if (!returned) return;
    for (const line of this.lines) {
      await deliverOnReturn(line);
      if (digest && !this.settings.digestTime) this.background(line.digest());
    }
  }

  /** What the person just did; a press counts as presence, an error may wake a line. */
  async observe(batch: LinesActionBatch) {
    if (!this.settings.awareness) return this.awareness.clear();
    this.awareness.add(batch);
    for (const action of batch.actions)
      if (action.kind === "error") this.background(wakeOnError(this, batch.device, action));
    if (batch.actions.some((a) => a.kind === "press")) await this.activity(batch.device);
  }

  private async save(notify = true) {
    await this.files.save(
      "lines.json",
      this.lines.map((l) => l.book.line),
    );
    if (notify) await Promise.all(this.lines.map((l) => l.memory.changed("lines.json")));
    this.changed();
  }

  create(raw: unknown) {
    return this.updates.run(async () => {
      const { data, template } = creation(raw);
      const id = identifier(
        data.name,
        this.lines.map((l) => l.book.line),
      );
      const config = { ...data, ...lineFields(template), id, createdAt: iso() };
      const line = new Line(this, LinesLineSchema.parse(config));
      await line.init();
      if (template) await install(line, template);
      this.lines.push(line);
      await this.save();
      this.background(line.greet());
      return line.book.line;
    });
  }

  async update(id: unknown, raw: unknown) {
    const patch = patchFields(LinesLinePatchSchema, raw);
    Object.assign(this.find(id).book.line, patch);
    await this.save("name" in patch || "role" in patch || "projects" in patch);
  }
  async reorder(raw: unknown) {
    const ids = z.string().array().parse(raw);
    if (new Set(ids).size !== this.lines.length || ids.length !== this.lines.length)
      throw new Error("Include each line once.");
    this.lines = ids.map((id) => this.find(id));
    await this.save();
  }
  remove(id: unknown) {
    return this.updates.run(async () => {
      if (this.lines.length === 1) throw new Error("Keep at least one line.");
      const line = this.find(id);
      await line.stop(true);
      const { sessionId, files } = line.book;
      await this.options.pool.close(sessionId);
      await this.options.logs.close(sessionId);
      if ((await this.options.logs.read(sessionId)).length)
        await this.options.logs.delete(sessionId);
      for (const task of line.book.tasks) this.inbox.clear(task.sessionId);
      this.inbox.clear(sessionId);
      this.lines.splice(this.lines.indexOf(line), 1);
      await this.save();
      await rm(files.root, { recursive: true, force: true });
    });
  }

  async change(raw: unknown) {
    await this.options.change(
      LinesSettingsSchema.parse({
        ...this.settings,
        ...patchFields(LinesSettingsPatchSchema, raw),
      }),
    );
    if (!this.settings.awareness) this.awareness.clear();
    this.changed();
  }

  async pause(id: unknown, paused: boolean) {
    const lines = id === undefined ? this.lines : [this.find(id)];
    if (id === undefined) {
      this.paused = paused;
      await this.files.save("paused.json", { paused });
    }
    const messages = [];
    for (const line of lines) {
      const { channels } = line.book;
      if (id !== undefined) channels.paused = paused;
      if (paused) {
        await line.watches.pause(true);
        messages.push(await line.tasks.stopAll(AbortSignal.timeout(20000)));
      } else if (!line.paused) {
        for (const watch of line.book.watches)
          if (channels.pausedWatches.includes(watch.id)) watch.enabled = true;
        channels.pausedWatches = [];
      }
      await line.book.save("channels", "watches");
    }
    return messages;
  }

  async relay(raw: Record<string, unknown>) {
    if (raw.kind === "activity")
      return this.activity(LinesDeviceSchema.parse(raw.device), raw.written === true);
    if (raw.kind === "link") {
      // A sandbox may take half an hour: the daemon's event must not wait for it.
      if (raw.online === true) this.background(this.startQueued());
      return;
    }
    if (raw.kind === "github.delivery") {
      const delivery = z.object({ id: z.string(), event: z.string(), body: z.string() }).parse(raw);
      return this.github.deliver(delivery.id, delivery.event, delivery.body);
    }
    if (raw.kind === "task.progress") {
      const { project, sessionId } = z
        .object({ project: z.string(), sessionId: z.string() })
        .parse(raw);
      return this.github.progress.update(project, sessionId, raw.progress);
    }
    const event = WakeEvent.parse(raw);
    if (event.kind === "task" && typeof raw.lineId === "string")
      return this.find(raw.lineId).event(event);
    const { project, sessionId } = event;
    const owns = (line: Line) =>
      line.book.tasks.find((t) => t.project === project && t.sessionId === sessionId);
    let line = this.lines.find(owns);
    let asked: z.infer<typeof Approval> | undefined;
    let routine = false;
    if (event.kind === "task") {
      if (!line) return;
      const task = owns(line);
      if (!task) return;
      if (event.explained) {
        this.inbox.explain(task.sessionId, event.explained);
        return;
      }
      // A routine approval goes to the line itself; the person sees it only if the line does not settle it.
      asked = event.pending && "approval" in event.pending ? event.pending.approval : undefined;
      routine =
        !!asked &&
        !(await line.tasks.assess(task, asked.id, AbortSignal.timeout(20_000)).then(
          (live) => live.critical,
          () => true,
        ));
      if (event.pending && !routine) this.ask(line, event.pending, task);
      if (event.resolved) this.inbox.clear(task.sessionId, event.resolved);
      if (event.state && ["finished", "failed", "interrupted", "stopped"].includes(event.state))
        this.inbox.clear(task.sessionId);
      if (event.resolved && !event.state) return;
      event.threadId = task.threadId;
      event.source = task.project + ": " + task.title;
      event.title = task.title;
      if (event.state) {
        task.state = event.state;
        task.updatedAt = iso();
        await line.book.save("tasks");
        if (event.state === "running" || event.state === "stopped") return;
      }
    } else if (event.kind === "incident") {
      line ??= this.lines.find(
        (l) => l.book.line.incidents && (!project || inScope(l.book, project)),
      );
      if (!line) return;
      event.threadId ??= owns(line)?.threadId;
    }
    const target = line ?? this.first;
    const name =
      event.kind === "incident"
        ? "incident"
        : event.state === "finished"
          ? "task.finished"
          : event.state === "failed"
            ? "task.failed"
            : null;
    for (const watch of target.book.watches)
      if (name && watch.enabled && "event" in watch.when && watch.when.event === name)
        this.background(target.watches.start(watch, Date.now(), event.body));
    try {
      await target.event(event);
    } finally {
      const task = asked && line ? owns(line) : undefined;
      if (asked && routine && line && task) await this.settle(line, task, asked);
    }
  }

  /** A request that waits on the person: the inbox, and a push for an approval. */
  private ask(line: Line, pending: z.infer<typeof Pending>, task: LinesTask) {
    this.inbox.add(line, pending, task);
    if ("approval" in pending)
      this.push(line.book.line, "Waiting for your approval: " + task.title);
  }

  /** A routine approval the line left unanswered (paused, failed or finished) is the person's. */
  private async settle(line: Line, task: LinesTask, asked: z.infer<typeof Approval>) {
    const live = await line.tasks
      .assess(task, asked.id, AbortSignal.timeout(20_000))
      .catch(() => undefined);
    if (!live || live.approval) this.ask(line, { approval: asked }, task);
  }

  async stop() {
    this.stopped = true;
    clearTimeout(this.timer);
    clearInterval(this.schedule);
    this.github.stop();
    await Promise.all([this.plugins.stop(), ...this.lines.map((l) => l.stop())]);
    await Promise.allSettled(this.ongoing);
    await this.files.settled();
  }
}
