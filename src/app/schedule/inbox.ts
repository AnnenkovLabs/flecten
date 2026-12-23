import type { Event } from "../../core/types";
import type { TerminalJob } from "../../terminal/jobs";
import { Monitor } from "./monitor";
import type { News } from "./prompt";

/** A feed for one watching command; it counts from `attach`. */
export interface MonitorFeed {
  output(chunk: string): void;
  attach(job: TerminalJob): void;
}

/** News of background commands that waits for its chat. It lives only as long as Flecten. */
export class Inbox {
  readonly #news = new Map<string, News[]>();
  readonly #monitors = new Map<string, Set<Monitor>>();
  readonly #monitorJobs = new Set<string>();

  constructor(private readonly now: () => number) {}

  monitor(
    chat: string,
    description: string,
    timeoutMinutes: number,
    protect?: (line: string) => string,
  ): MonitorFeed {
    const monitor = new Monitor(description, timeoutMinutes, this.now, protect);
    return {
      output: monitor.output,
      attach: (job) => {
        const { id, startedAt } = job.snapshot();
        this.#monitorJobs.add(JSON.stringify([chat, id, startedAt]));
        this.#monitors.set(chat, (this.#monitors.get(chat) ?? new Set()).add(monitor));
        monitor.attach(job);
      },
    };
  }

  /** A background command that exits while its chat is idle brings the chat back. */
  note(event: Event, running: (chat: string) => boolean) {
    const chat = event.sessionId;
    const leaf = event.type === "worker.event" ? event.event : event;
    if (!chat || leaf.type !== "job.finished") return;
    const { job, notify } = leaf;
    if (this.#monitorJobs.delete(JSON.stringify([chat, job.id, job.startedAt]))) return;
    // ponytail: a command that exits after the last step of a running turn waits for the next
    // run; track which notices a run has read if that ever matters.
    if (!notify || job.status === "stopped" || running(chat)) return;
    this.restore(chat, [{ kind: "job", job }]);
  }

  restore(chat: string, news: readonly News[]) {
    if (news.length) this.#news.set(chat, [...news, ...(this.#news.get(chat) ?? [])]);
  }

  /** The chats that have something, or may soon. */
  chats() {
    for (const [chat, monitors] of this.#monitors) {
      for (const monitor of monitors) if (monitor.closed) monitors.delete(monitor);
      if (!monitors.size) this.#monitors.delete(chat);
    }
    return [...new Set([...this.#news.keys(), ...this.#monitors.keys()])];
  }

  due(chat: string, now: number) {
    return this.#news.has(chat) || [...(this.#monitors.get(chat) ?? [])].some((m) => m.due(now));
  }

  take(chat: string, now: number): News[] {
    const news = [...(this.#news.get(chat) ?? [])];
    this.#news.delete(chat);
    for (const monitor of this.#monitors.get(chat) ?? []) {
      const report = monitor.take(now);
      if (report) news.push({ kind: "monitor", report });
    }
    return news;
  }

  /** Stops watching for this chat and drops what waits for it. */
  silence(chat: string) {
    for (const monitor of this.#monitors.get(chat) ?? []) monitor.stop();
    this.#monitors.delete(chat);
    this.#news.delete(chat);
  }
}
