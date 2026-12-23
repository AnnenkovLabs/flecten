import { existsSync } from "node:fs";
import { z } from "zod";
import {
  type ScheduleEntry,
  ScheduleSaveSchema,
  type ScheduleView,
} from "../../../shared/schedule";
import type { RunResult } from "../../core/types";
import { sessionPaths } from "../../store/paths";
import { redact } from "../../util/redact";
import { type SessionPool, TaskLimitError } from "../session-pool";
import { finished, missed, notStarted, saved, started, viewOf } from "./edit";
import { Inbox } from "./inbox";
import { type News, wakePrompt } from "./prompt";
import { ScheduleStore } from "./store";

const SECOND = 1000;
const RETRY = 60 * SECOND;
const STALE = 7 * 86_400 * SECOND;
const MAX_TRIES = 3;

export interface ScheduleOptions {
  cwd: string;
  pool: Pick<SessionPool, "send" | "subscribe" | "running" | "flush">;
  trusted(): boolean;
  /** Throws for a model address that is not configured. */
  checkModel(model: string): void;
  /** Fixes the model of a new chat before its first run. */
  choose(sessionId: string, model: string): Promise<unknown>;
  rename(sessionId: string, title: string): Promise<unknown>;
  error(error: unknown): void;
  now?: () => number;
}

/**
 * Everything that brings a chat back by itself: saved schedules and wake-ups, and the news of
 * background commands. One timer; a busy chat gets all that waits for it in one internal run,
 * which is never counted as words of the user.
 */
export class ScheduleService {
  readonly #store: ScheduleStore;
  readonly #now: () => number;
  #timer: ReturnType<typeof setInterval> | undefined;
  readonly #unsubscribe: () => void;
  readonly #listeners = new Set<(schedules: ScheduleView[]) => void>();
  /** Entries asked to run now. */
  readonly #forced = new Set<string>();
  readonly #running = new Set<string>();
  readonly #sending = new Set<string>();
  /** Entries and chats whose run did not start, and when to try again. */
  readonly #wait = new Map<string, { until: number; tries: number }>();
  readonly #inbox: Inbox;
  readonly #runs = new Set<Promise<void>>();
  #ticking: Promise<void> | undefined;
  #closed = false;

  constructor(private readonly options: ScheduleOptions) {
    this.#store = new ScheduleStore(options.cwd);
    this.#now = options.now ?? Date.now;
    this.#inbox = new Inbox(this.#now);
    this.#unsubscribe = options.pool.subscribe((event) =>
      this.#inbox.note(event, (chat) => options.pool.running(chat)),
    );
  }

  /** Called after interrupted chats were resumed, so a due run never gets in their way. */
  start() {
    if (this.#closed || this.#timer) return;
    this.#timer = setInterval(() => this.kick(), SECOND);
    this.#timer.unref();
  }

  subscribe(listener: (schedules: ScheduleView[]) => void) {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  async #change(edit: (entries: ScheduleEntry[]) => ScheduleEntry[]) {
    if (!(await this.#store.change(edit))) return;
    const views = (await this.#store.list()).map(viewOf);
    for (const listener of this.#listeners) listener(views);
  }

  #exists(chat: string) {
    return existsSync(sessionPaths(this.options.cwd, chat).events);
  }

  async list(): Promise<ScheduleView[]> {
    await this.#change((entries) =>
      entries.filter((entry) => entry.newChat || this.#exists(entry.chat)),
    );
    return (await this.#store.list()).map(viewOf);
  }

  async save(raw: unknown): Promise<ScheduleView> {
    const parsed = ScheduleSaveSchema.safeParse(raw);
    if (!parsed.success) throw new Error(z.prettifyError(parsed.error));
    const input = parsed.data;
    if (input.model) this.options.checkModel(input.model);
    let entry: ScheduleEntry | undefined;
    await this.#change((entries) => {
      const next = saved(entries, input, this.#now());
      entry = next.entry;
      return next.entries;
    });
    const result = entry as ScheduleEntry;
    this.#wait.delete(result.id);
    return viewOf(result);
  }

  async delete(id: string) {
    await this.#find(id);
    this.#forced.delete(id);
    await this.#change((entries) => entries.filter((entry) => entry.id !== id));
  }

  async run(id: string) {
    await this.#find(id);
    if (!this.options.trusted()) throw new Error("Accept project trust to run schedules.");
    this.#wait.delete(id);
    this.#forced.add(id);
    this.kick();
  }

  async #find(id: string) {
    const entry = (await this.#store.list()).find((item) => item.id === id);
    if (!entry) throw new Error(`Unknown schedule: ${id}. Use schedule_list.`);
    return entry;
  }

  /** A deleted chat takes what targets it along. */
  async forget(chat: string) {
    this.#silence(chat);
    await this.#change((entries) =>
      entries.filter((entry) => entry.newChat || entry.chat !== chat),
    );
  }

  #silence(chat: string) {
    this.#inbox.silence(chat);
    this.#wait.delete(chat);
  }

  monitor(...args: Parameters<Inbox["monitor"]>) {
    return this.#inbox.monitor(...args);
  }

  /** True while this runtime has to stay alive for something to happen later. */
  async holds() {
    if (this.#inbox.chats().length) return true;
    return (await this.#store.list()).some((entry) => entry.enabled && entry.nextRun);
  }

  kick() {
    void this.tick().catch(this.options.error);
  }

  /** Starts what is due. Runs go on after it resolves; see `idle`. */
  tick(): Promise<void> {
    this.#ticking ??= this.#tick().finally(() => {
      this.#ticking = undefined;
    });
    return this.#ticking;
  }

  async idle() {
    await this.#ticking;
    await Promise.all(this.#runs);
  }

  #ready(key: string, now: number) {
    return (this.#wait.get(key)?.until ?? 0) <= now;
  }

  async #tick() {
    const now = this.#now();
    const due = (await this.#store.list()).filter(
      (entry) =>
        !this.#running.has(entry.id) &&
        this.#ready(entry.id, now) &&
        (this.#forced.has(entry.id) ||
          (entry.enabled && entry.nextRun !== undefined && Date.parse(entry.nextRun) <= now)),
    );
    const waking = this.#inbox.chats();
    if (this.#closed || (!due.length && !waking.length) || !this.options.trusted()) return;
    const late = new Set(
      due
        .filter((entry) => !this.#forced.has(entry.id))
        .filter((entry) => now - Date.parse(entry.nextRun as string) >= STALE)
        .map((entry) => entry.id),
    );
    if (late.size)
      await this.#change((entries) =>
        entries.map((entry) => (late.has(entry.id) ? missed(entry, now) : entry)),
      );
    const waiting = due.filter((entry) => !late.has(entry.id));
    for (const entry of waiting.filter((item) => item.newChat))
      this.#start(`s_${crypto.randomUUID()}`, [entry], []);
    const own = waiting.filter((entry) => !entry.newChat);
    for (const chat of new Set([...own.map((entry) => entry.chat), ...waking])) {
      if (this.#sending.has(chat) || this.options.pool.running(chat) || !this.#ready(chat, now))
        continue;
      const entries = own.filter((entry) => entry.chat === chat);
      if (!entries.length && !this.#inbox.due(chat, now)) continue;
      if (!this.#exists(chat)) await this.forget(chat);
      else this.#start(chat, entries, this.#inbox.take(chat, now));
    }
  }

  #start(chat: string, entries: ScheduleEntry[], news: News[]) {
    this.#sending.add(chat);
    for (const { id } of entries) this.#running.add(id);
    const run = this.#send(chat, entries, news)
      .catch(this.options.error)
      .finally(() => {
        this.#runs.delete(run);
        this.#sending.delete(chat);
        for (const { id } of entries) this.#running.delete(id);
      });
    this.#runs.add(run);
  }

  async #send(chat: string, entries: ScheduleEntry[], news: News[]) {
    const now = this.#now();
    const ids = new Set(entries.map((entry) => entry.id));
    const fresh = entries[0]?.newChat ? entries[0] : undefined;
    let begun: Promise<void> | undefined;
    const unsubscribe = this.options.pool.subscribe((event) => {
      if (event.type !== "session.started" || event.sessionId !== chat || begun) return;
      begun = this.#started(chat, ids, now, fresh?.title).catch(this.options.error);
    });
    let result: RunResult | undefined;
    let failure: unknown;
    try {
      if (fresh?.model) await this.options.choose(chat, fresh.model);
      result = (await this.options.pool.send({
        type: "run",
        sessionId: chat,
        prompt: wakePrompt(entries, news, now),
        internal: true,
      })) as RunResult | undefined;
    } catch (error) {
      failure = error;
    } finally {
      unsubscribe();
    }
    await begun;
    // Quitting: the saved "running" outcome is settled by the next start.
    if (this.#closed) return;
    const detail = redact(String(failure ?? result?.summary ?? "")).slice(0, 300);
    if (!begun) return this.#failedToStart(chat, ids, news, failure, detail);
    const reason = result?.stopReason;
    const outcome =
      reason === "stopped" ? "stopped" : reason === "done" || reason === "end" ? "done" : "failed";
    // The user stopped what came back by itself: nothing else brings this chat back.
    if (outcome === "stopped") this.#silence(chat);
    await this.#change((all) =>
      all.flatMap((entry) => {
        if (outcome === "stopped" && entry.wake && entry.chat === chat) return [];
        if (!ids.has(entry.id)) return [entry];
        return finished(entry, outcome, detail) ?? [];
      }),
    );
  }

  async #started(chat: string, ids: Set<string>, now: number, title: string | undefined) {
    this.#wait.delete(chat);
    for (const id of ids) {
      this.#forced.delete(id);
      this.#wait.delete(id);
    }
    await this.#change((entries) =>
      entries.map((entry) => (ids.has(entry.id) ? started(entry, chat, now) : entry)),
    );
    if (!title) return;
    await this.options.pool.flush(chat);
    await this.options.rename(chat, title);
  }

  /** A busy chat or a full task list is only a delay; anything else counts as a failure. */
  async #failedToStart(
    chat: string,
    ids: Set<string>,
    news: News[],
    failure: unknown,
    detail: string,
  ) {
    this.#inbox.restore(chat, news);
    if (failure instanceof TaskLimitError || this.options.pool.running(chat)) return;
    this.options.error(failure ?? new Error("The chat did not start."));
    const until = this.#now() + RETRY;
    for (const key of [chat, ...ids]) {
      this.#forced.delete(key);
      this.#wait.set(key, { until, tries: (this.#wait.get(key)?.tries ?? 0) + 1 });
    }
    if (!ids.size && (this.#wait.get(chat)?.tries ?? 0) >= MAX_TRIES) this.#silence(chat);
    await this.#change((entries) =>
      entries.map((entry) => (ids.has(entry.id) ? notStarted(entry, detail) : entry)),
    );
  }

  async dispose() {
    this.#closed = true;
    clearInterval(this.#timer);
    this.#unsubscribe();
    await this.#store.settled();
  }
}
