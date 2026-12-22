import { z } from "zod";
import { day } from "../files";
import { RateLimited } from "./api";
import { dependencies } from "./dependencies";
import { checkFailed, comment, conflicted, labelled, opened, unlabelled } from "./events";
import type { GitHub } from "./github";
import { CheckRuns, Comment, Issue, IssueEvent, Pull } from "./schemas";

const MINUTE = 60_000;
const LIVE = ["queued", "running", "waiting_answer", "waiting_approval"];
const LABEL = { name: "flecten", color: "5ec4e6", description: "Flecten works on this" };
const number = (url: string | undefined) => Number(url?.split("/").pop());

/** Checks GitHub for what the webhooks would have said: every minute, or every 15 on a server that gets webhooks. */
export class Poller {
  private timer: ReturnType<typeof setInterval> | undefined;
  private last = 0;
  constructor(private gh: GitHub) {}

  start() {
    this.timer = setInterval(() => this.gh.home.background(this.tick()), MINUTE);
    this.timer.unref();
  }
  stop() {
    clearInterval(this.timer);
  }

  private tick() {
    const every = this.gh.app.hook ? 15 * MINUTE : MINUTE;
    if (Date.now() - this.last < every - 1000) return Promise.resolve();
    this.last = Date.now();
    return this.cycle();
  }

  async cycle() {
    const { app, home } = this.gh;
    if (!app.app || home.paused || Date.now() < app.api.pausedUntil) return;
    try {
      if (Date.now() - app.store.data.refreshedAt > 10 * MINUTE) await app.refresh();
      for (const [repo, owner] of await this.gh.owners(true))
        if (!owner.line.paused)
          await this.repo(repo).catch((error) => {
            if (error instanceof RateLimited) throw error;
          });
      await this.gh.cards.poll();
    } catch (error) {
      // 403 or 429: wait at least five minutes, longer when GitHub says so.
      if (error instanceof RateLimited)
        app.api.pausedUntil = Math.max(error.until, Date.now() + 5 * MINUTE);
    }
    const seen = app.store.data.seen;
    for (const [id, at] of Object.entries(seen)) if (Date.now() - at > 7 * day) delete seen[id];
    this.forget();
    await app.store.save();
  }

  /** Drops the binds of tasks long settled or gone, and comment records nothing has touched. */
  private forget() {
    const { binds, comments } = this.gh.app.store.data;
    // Every line's ledger: a hand-off moves a task to another line and leaves its bind behind.
    const tasks = new Map(
      this.gh.home.lines.flatMap((l) =>
        l.book.tasks.map((t): [string, typeof t] => [`${t.project}/${t.sessionId}`, t]),
      ),
    );
    for (const key of Object.keys(binds)) {
      const task = tasks.get(key);
      const settled = task && !LIVE.includes(task.state);
      if (!task || (settled && Date.now() - Date.parse(task.updatedAt) > 7 * day))
        delete binds[key];
    }
    for (const [key, record] of Object.entries(comments)) {
      record.updatedAt ??= Date.now();
      if (Date.now() - record.updatedAt > 90 * day) delete comments[key];
    }
  }

  /** One conditional GET: an unchanged answer (304) costs nothing and is `undefined`. */
  private async feed<T>(
    repo: string,
    name: string,
    path: string,
    schema: z.ZodType<T>,
  ): Promise<T | undefined> {
    const { store } = this.gh.app;
    const key = `${repo}:${name}`;
    const known = store.data.etags[key];
    const etag = known?.startsWith(`${path} `) ? known.slice(path.length + 1) : undefined;
    const reply = await this.gh.app.api.send(
      "GET",
      path,
      await this.gh.app.repoToken(repo),
      schema,
      { etag },
    );
    if (reply.status === 304) return undefined;
    if (reply.etag) store.data.etags[key] = `${path} ${reply.etag}`;
    return reply.data;
  }

  /** The newest creation time handled per feed; a feed starts from now, never from history. */
  private cursor(repo: string, name: string) {
    const { cursors } = this.gh.app.store.data;
    cursors[`${repo}:${name}`] ??= new Date().toISOString();
    return cursors[`${repo}:${name}`] ?? "";
  }
  private advance(repo: string, name: string, at: string) {
    const { cursors } = this.gh.app.store.data;
    if (at > (cursors[`${repo}:${name}`] ?? "")) cursors[`${repo}:${name}`] = at;
  }

  private async repo(repo: string) {
    const { app } = this.gh;
    const token = await app.repoToken(repo);
    if (!app.store.data.labelReady.includes(repo)) {
      await app.api
        .send("POST", `/repos/${repo}/labels`, token, z.unknown(), { body: LABEL })
        .catch(() => undefined);
      app.store.data.labelReady.push(repo);
    }
    for (const [name, path] of [
      ["comments", "issues/comments"],
      ["review", "pulls/comments"],
    ] as const) {
      const since = this.cursor(repo, name);
      const list = await this.feed(
        repo,
        name,
        `/repos/${repo}/${path}?since=${encodeURIComponent(since)}&per_page=100`,
        Comment.array(),
      );
      for (const item of (list ?? []).filter((c) => c.created_at > since)) {
        await comment(this.gh, repo, number(item.issue_url ?? item.pull_request_url), item);
        this.advance(repo, name, item.created_at);
      }
    }
    const since = this.cursor(repo, "issues");
    const fresh = await this.feed(
      repo,
      "issues",
      `/repos/${repo}/issues?state=open&sort=created&direction=asc&since=${encodeURIComponent(since)}&per_page=100`,
      Issue.array(),
    );
    for (const item of (fresh ?? []).filter((i) => i.created_at > since)) {
      const pull = item.pull_request
        ? (await this.gh.get(repo, `/repos/${repo}/pulls/${item.number}`, Pull)).data
        : undefined;
      await opened(this.gh, repo, item, pull);
      this.advance(repo, "issues", item.created_at);
    }
    await this.labels(repo);
    await this.pulls(repo);
  }

  /** Issues that carry the `flecten` label now against the last poll: new ones wake the line, gone ones stop its tasks. */
  private async labels(repo: string) {
    const { store } = this.gh.app;
    const issues = await this.feed(
      repo,
      "labelled",
      `/repos/${repo}/issues?state=open&labels=flecten&per_page=100`,
      Issue.array(),
    );
    if (!issues) return;
    const now = issues.map((i) => i.number);
    const before = store.data.labelled[repo];
    store.data.labelled[repo] = now;
    if (!before) return;
    for (const n of now.filter((n) => !before.includes(n))) {
      const events = await this.gh.get(
        repo,
        `/repos/${repo}/issues/${n}/events?per_page=100`,
        IssueEvent.array(),
      );
      const event = events.data?.findLast(
        (e) => e.event === "labeled" && e.label?.name === "flecten",
      );
      if (event?.actor) await labelled(this.gh, repo, n, event.actor.login, event.created_at);
    }
    for (const n of before.filter((n) => !now.includes(n))) await unlabelled(this.gh, repo, n);
  }

  /** Open pull requests: the person's conflicts and failing checks, and the dependency bots' updates. */
  private async pulls(repo: string) {
    const person = this.gh.app.person;
    const { data: list } = await this.gh.get(
      repo,
      `/repos/${repo}/pulls?state=open&per_page=100`,
      Pull.array(),
    );
    for (const item of (list ?? []).filter((p) => person && p.user?.login === person)) {
      if (
        this.gh.app.store.data.heads[`${repo}#${item.number}`] !==
        `${item.head.sha}:${item.base.sha}`
      ) {
        const detail = (await this.gh.get(repo, `/repos/${repo}/pulls/${item.number}`, Pull)).data;
        if (detail) await conflicted(this.gh, repo, detail);
      }
      const runs = await this.feed(
        repo,
        `checks:${item.number}`,
        `/repos/${repo}/commits/${item.head.sha}/check-runs?per_page=100`,
        CheckRuns,
      );
      for (const run of runs?.check_runs ?? []) await checkFailed(this.gh, repo, item.number, run);
    }
    await dependencies(this.gh, repo, list ?? [], (...args) => this.feed(...args));
  }
}
