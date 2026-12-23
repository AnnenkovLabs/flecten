import prompt from "../../prompts/pull-request-watch.md" with { type: "text" };
import type { Pull } from "../../shared/git";
import type { Event, RoutedCommand } from "../core/types";
import { GitHubFailure, type GitHubRepo } from "../github/api";
import { collectNews, type NewsItem } from "../github/news";
import type { readPullSnapshot } from "../github/read";
import { redact } from "../util/redact";
import type { PullLinks, StoredLink } from "./pull-links";

type Entry = Awaited<ReturnType<PullLinks["entries"]>>[number];
type Snapshot = Awaited<ReturnType<typeof readPullSnapshot>>;
type Polling = { next: number; delay: number; failures: number; terminalFailures: number };
const SECOND = 1000;
const PENDING = 30 * SECOND;
const IDLE = 120 * SECOND;
const UNWATCHED = 300 * SECOND;
const MAX_BACKOFF = 900 * SECOND;

interface Options {
  cwd: string;
  links: PullLinks;
  read: typeof readPullSnapshot;
  trusted(): boolean;
  busy(sessionId: string): boolean | Promise<boolean>;
  send(command: RoutedCommand): Promise<unknown>;
  suppressEnd(sessionId: string, key: string): boolean;
  error(error: unknown): void;
  now?: () => number;
}

function repoOf(cwd: string, pull: Pull): GitHubRepo {
  return { cwd, repo: pull.repo, host: new URL(pull.url).hostname };
}

function period({ watching, pull }: StoredLink) {
  return watching ? (pull.checks === "pending" ? PENDING : IDLE) : UNWATCHED;
}

function note(text: string): NewsItem {
  return { kind: "state", text };
}

function watchPrompt(pull: Pull, items: string[]): string {
  const line = (text: string) => text.replaceAll("\r", " ").replaceAll("\n", " ");
  return [
    prompt.trim(),
    "",
    "# Pull request",
    redact(line(`${pull.repo}#${pull.number}: ${pull.title}`)),
    redact(pull.url),
    `Branch: ${redact(line(pull.head))}`,
    `Head commit: ${redact(line(pull.headSha))}`,
    "",
    "# News",
    ...items.map((item) => `- ${item}`),
  ].join("\n");
}

export class PullWatch {
  readonly #lifetime = new AbortController();
  readonly #polls = new Map<string, Polling>();
  readonly #tasks = new Map<string, Promise<void>>();
  readonly #waiting = new Set<string>();
  readonly #sending = new Set<string>();
  readonly #origin = new Map<
    string,
    { starting: boolean; talker: boolean; worker: boolean; stopped: boolean }
  >();
  readonly #timer: ReturnType<typeof setInterval>;
  readonly #now: () => number;

  constructor(private readonly options: Options) {
    this.#now = options.now ?? Date.now;
    this.#timer = setInterval(() => this.kick(), SECOND);
    this.#timer.unref();
  }

  refresh(sessionId: string, key: string) {
    this.#polls.delete(this.#id({ sessionId, key }));
    this.kick();
  }

  requestStop(sessionId: string, workerOnly: boolean) {
    const origin = this.#origin.get(sessionId);
    if (origin && (origin.worker || (!workerOnly && (origin.starting || origin.talker))))
      origin.stopped = true;
  }

  kick() {
    void this.poll().catch(this.options.error);
  }

  async poll() {
    if (!this.options.trusted() || this.#lifetime.signal.aborted) return;
    const entries = await this.options.links.entries();
    if (this.#lifetime.signal.aborted || !this.options.trusted()) return;
    const current = new Set(entries.map((entry) => this.#id(entry)));
    for (const id of this.#polls.keys()) if (!current.has(id)) this.#polls.delete(id);
    const started: Promise<void>[] = [];
    for (const entry of entries) {
      if (this.#tasks.size >= 4) break;
      const host = new URL(entry.link.pull.url).hostname;
      const repo = `${host}/${entry.link.pull.repo.toLowerCase()}`;
      if (this.#tasks.has(repo)) continue;
      const id = this.#id(entry);
      const poll = this.#polls.get(id) ?? {
        next: 0,
        delay: period(entry.link),
        failures: 0,
        terminalFailures: 0,
      };
      const pending =
        Boolean(entry.link.pending?.length) &&
        !this.#waiting.has(entry.sessionId) &&
        !this.#sending.has(entry.sessionId);
      if (!entry.link.watching && !entry.link.pending?.length && entry.link.pull.state !== "open")
        continue;
      if (poll.next > this.#now() && (!pending || poll.failures > 0)) continue;
      this.#polls.set(id, poll);
      const task = this.#process(entry, poll, pending)
        .catch(this.options.error)
        .finally(() => this.#tasks.delete(repo));
      this.#tasks.set(repo, task);
      started.push(task);
    }
    await Promise.all(started);
  }

  note(event: Event) {
    const { sessionId } = event;
    if (!sessionId) return;
    const origin = this.#origin.get(sessionId);
    const worker = event.type === "worker.event";
    const leaf = worker ? event.event : event;
    if (origin && leaf.type === "session.started") {
      if (worker) origin.worker ||= origin.talker;
      else if (leaf.internal && origin.starting) {
        origin.starting = false;
        origin.talker = true;
      } else if (!leaf.internal) this.#origin.delete(sessionId);
    }
    if (leaf.type !== "session.finished") return;
    if (origin && (worker ? origin.worker : origin.talker)) {
      if (leaf.result.stopReason === "stopped" && origin.stopped) {
        this.#origin.delete(sessionId);
        void this.#stop(sessionId).catch(this.options.error);
        return;
      }
      if (worker) origin.worker = false;
      else origin.talker = false;
      if (!origin.worker && !origin.talker) this.#origin.delete(sessionId);
    }
    if (this.#waiting.delete(sessionId)) {
      const timer = setImmediate(() => this.kick());
      timer.unref();
    }
  }

  async #stop(sessionId: string) {
    this.#waiting.delete(sessionId);
    for (const { key } of (await this.options.links.entries()).filter(
      (entry) => entry.sessionId === sessionId,
    ))
      await this.options.links.update(sessionId, key, (link) => ({
        ...link,
        watching: false,
        pending: [],
      }));
  }

  #id(entry: Pick<Entry, "sessionId" | "key">) {
    return JSON.stringify([entry.sessionId, entry.key]);
  }

  #pollRead(entry: Entry) {
    return this.options.read(
      repoOf(this.options.cwd, entry.link.pull),
      entry.link.pull.number,
      this.#lifetime.signal,
    );
  }

  async #process(entry: Entry, poll: Polling, delivering: boolean) {
    const { sessionId, key } = entry;
    const apply = async (snapshot: Snapshot) => {
      await this.options.links.update(sessionId, key, (link) => {
        if (link.generation !== entry.link.generation) return link;
        if (!link.watching)
          return {
            ...link,
            pull: snapshot.detail.pull,
            pending: link.pending?.filter(
              (item) => item.kind !== "check" || item.headSha === snapshot.detail.pull.headSha,
            ),
          };
        const moved = Boolean(link.seen && link.seen.headSha !== snapshot.detail.pull.headSha);
        const now = this.#now();
        const headAt = moved ? now : link.headAt;
        const includeChecks = headAt === undefined || headAt + PENDING <= now;
        const { seen, entries, ended } = collectNews(
          link.seen,
          snapshot.detail,
          snapshot.viewer,
          snapshot.associations,
          includeChecks,
        );
        const suppress = ended && this.options.suppressEnd(sessionId, key);
        poll.delay = snapshot.detail.checks.some(
          (check) => check.state === "pending" || check.state === "action_required",
        )
          ? PENDING
          : IDLE;
        poll.next = now + (includeChecks ? poll.delay : PENDING);
        return {
          ...link,
          pull: snapshot.detail.pull,
          watching: !ended,
          seen,
          headAt,
          rounds: moved ? 0 : link.rounds,
          pending: suppress
            ? []
            : [
                ...(link.pending ?? []).filter(
                  (item) => item.kind !== "check" || item.headSha === seen.headSha,
                ),
                ...entries,
              ],
        };
      });
    };

    if (!entry.link.unavailable) {
      try {
        const read = await this.#pollRead(entry);
        if (this.#lifetime.signal.aborted || !this.options.trusted()) return;
        poll.failures = 0;
        poll.terminalFailures = 0;
        poll.next = this.#now() + period({ ...entry.link, pull: read.detail.pull });
        await apply(read);
      } catch (error) {
        await this.#failed(entry, poll, error);
        return;
      }
    }
    const latest = (await this.options.links.entries()).find(
      (item) => item.sessionId === sessionId && item.key === key,
    );
    if (
      !latest?.link.pending?.length ||
      this.#waiting.has(sessionId) ||
      this.#sending.has(sessionId)
    )
      return;
    if (await this.options.busy(sessionId)) {
      this.#waiting.add(sessionId);
      return;
    }
    // A poll that just generated news also rereads it before starting the run.
    if (!delivering && !latest.link.unavailable) {
      try {
        const snapshot = await this.#pollRead(latest);
        if (this.#lifetime.signal.aborted || !this.options.trusted()) return;
        await apply(snapshot);
      } catch (error) {
        await this.#failed(latest, poll, error);
        return;
      }
    }
    if (await this.options.busy(sessionId)) {
      this.#waiting.add(sessionId);
      return;
    }
    if (!this.options.trusted() || this.#lifetime.signal.aborted || this.#sending.has(sessionId))
      return;
    await this.#wake(latest, poll);
  }

  async #failed(entry: Entry, poll: Polling, error: unknown) {
    if (this.#lifetime.signal.aborted) return;
    poll.failures++;
    if (error instanceof GitHubFailure && (error.kind === "auth" || error.kind === "not_found"))
      poll.terminalFailures++;
    else poll.terminalFailures = 0;
    poll.next = this.#now() + Math.min(poll.delay * 2 ** poll.failures, MAX_BACKOFF);
    if (poll.terminalFailures < 5 || !entry.link.watching) return;
    await this.options.links.update(entry.sessionId, entry.key, (link) =>
      link.watching
        ? {
            ...link,
            watching: false,
            unavailable: true,
            pending: [note("Flecten can no longer read this pull request.")],
          }
        : link,
    );
    poll.next = 0;
    poll.failures = 0;
  }

  async #wake({ sessionId, key }: Entry, poll: Polling) {
    this.#sending.add(sessionId);
    let sent: StoredLink | undefined;
    let message: string | undefined;
    try {
      await this.options.links.update(sessionId, key, (link) => {
        if (!link.pending?.length || this.#lifetime.signal.aborted || !this.options.trusted())
          return link;
        sent = link;
        const commentsOnly =
          link.pending.every((item) => item.kind === "comment") &&
          (link.wakeHead === undefined || link.wakeHead === link.pull.headSha);
        const rounds = commentsOnly ? (link.rounds ?? 0) + 1 : 0;
        const paused = rounds >= 10;
        const items = link.pending.map((item) => item.text);
        if (paused) items.push("Flecten paused the watch after 10 rounds of comments.");
        message = watchPrompt(link.pull, items);
        return {
          ...link,
          rounds,
          wakeHead: link.pull.headSha,
          watching: link.watching && !paused,
          pending: [],
          unavailable: false,
          news: { at: new Date(this.#now()).toISOString(), items },
        };
      });
      if (message && sent && !this.#lifetime.signal.aborted && this.options.trusted()) {
        const previous = sent;
        if (previous.unavailable) poll.next = this.#now() + UNWATCHED;
        this.#origin.set(sessionId, {
          starting: true,
          talker: false,
          worker: false,
          stopped: false,
        });
        void this.options
          .send({ type: "run", sessionId, prompt: message, internal: true })
          .catch(async (error: unknown) => {
            this.#origin.delete(sessionId);
            if (this.#lifetime.signal.aborted) return;
            await this.options.links.update(sessionId, key, (link) =>
              link.generation !== previous.generation
                ? link
                : {
                    ...link,
                    news: previous.news,
                    watching: previous.watching,
                    rounds: previous.rounds,
                    wakeHead: previous.wakeHead,
                    unavailable: previous.unavailable,
                    pending: [...(previous.pending ?? []), ...(link.pending ?? [])],
                  },
            );
            poll.next = this.#now() + PENDING;
            poll.failures = 1;
            this.options.error(error);
          })
          .catch(this.options.error)
          .finally(() => {
            this.#sending.delete(sessionId);
            this.kick();
          });
        return;
      }
    } catch (error) {
      this.#sending.delete(sessionId);
      throw error;
    }
    this.#sending.delete(sessionId);
  }

  async dispose() {
    this.#lifetime.abort();
    clearInterval(this.#timer);
    await Promise.allSettled(this.#tasks.values());
  }
}
