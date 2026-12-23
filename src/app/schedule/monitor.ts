import type { TerminalJob, TerminalJobSnapshot } from "../../terminal/jobs";

/** Lines this close together are one event. */
export const BATCH_MS = 2_000;
const MINUTE = 60_000;
const MAX_LINES_PER_MINUTE = 100;
const MAX_REPORTS = 20;
const REPORT_WINDOW = 10 * MINUTE;
const KEPT_LINES = 100;
const LINE_CHARS = 500;

export interface MonitorReport {
  description: string;
  job: string;
  lines: string[];
  omitted: number;
  /** Set on the last report of a monitor. */
  ended?: string;
}

/** What a watching command printed and has not reached its chat yet. */
export class Monitor {
  #job?: TerminalJob;
  #partial = "";
  #lines: string[] = [];
  #omitted = 0;
  #since: number | undefined;
  #recent: number[] = [];
  #reports: number[] = [];
  #ended: string | undefined;
  #flooded = false;
  /** Nothing more will ever be reported. */
  closed = false;

  constructor(
    readonly description: string,
    private readonly timeoutMinutes: number,
    private readonly now: () => number,
    private readonly protect: (line: string) => string = (line) => line,
  ) {}

  readonly output = (chunk: string) => {
    if (this.closed || this.#flooded) return;
    const parts = (this.#partial + chunk).split("\n");
    this.#partial = (parts.pop() as string).slice(0, LINE_CHARS);
    for (const part of parts) this.#line(part);
  };

  #line(raw: string) {
    const line = this.protect(Bun.stripANSI(raw).trimEnd()).slice(0, LINE_CHARS);
    if (!line || this.#flooded) return;
    const now = this.now();
    this.#since ??= now;
    this.#lines.push(line);
    if (this.#lines.length > KEPT_LINES) {
      this.#lines.shift();
      this.#omitted++;
    }
    this.#recent = [...this.#recent.filter((at) => at > now - MINUTE), now];
    if (this.#recent.length > MAX_LINES_PER_MINUTE)
      this.#flood(`more than ${MAX_LINES_PER_MINUTE} lines in a minute`);
  }

  #flood(what: string) {
    this.#flooded = true;
    this.#ended = `Flecten stopped this monitor: it produced ${what}. Start a new one whose command prints only the lines worth acting on.`;
    void this.#job?.stop();
  }

  attach(job: TerminalJob) {
    this.#job = job;
    job.onFinished((snapshot) => this.#finished(snapshot));
    const snapshot = job.snapshot();
    if (snapshot.status !== "running") this.#finished(snapshot);
    else if (this.#flooded) void job.stop();
  }

  #finished(job: TerminalJobSnapshot) {
    if (this.closed || this.#flooded) return;
    // Stopped by the agent or the user: they know, so there is nothing to tell.
    if (job.status === "stopped") return this.stop();
    if (this.#partial) this.#line(this.#partial);
    this.#partial = "";
    this.#ended ??= job.timedOut
      ? `The monitor reached its limit of ${this.timeoutMinutes} minutes and was stopped.`
      : `The command ended with exit code ${job.exitCode ?? "unknown"}. The monitor is over.`;
  }

  stop() {
    this.closed = true;
    this.#lines = [];
    void this.#job?.stop();
  }

  get job() {
    return this.#job;
  }

  due(now: number) {
    if (this.closed) return false;
    if (this.#ended) return true;
    return this.#since !== undefined && now - this.#since >= BATCH_MS;
  }

  take(now: number): MonitorReport | undefined {
    if (!this.due(now)) return undefined;
    this.#reports = [...this.#reports.filter((at) => at > now - REPORT_WINDOW), now];
    if (!this.#ended && this.#reports.length >= MAX_REPORTS)
      this.#flood(`${MAX_REPORTS} events in ${REPORT_WINDOW / MINUTE} minutes`);
    const report: MonitorReport = {
      description: this.description,
      job: this.#job?.id ?? "unknown",
      lines: this.#lines,
      omitted: this.#omitted,
      ...(this.#ended ? { ended: this.#ended } : {}),
    };
    this.#lines = [];
    this.#omitted = 0;
    this.#since = undefined;
    this.closed = this.#ended !== undefined;
    return report;
  }
}
