import { z } from "zod";
import { type LinesGitHubState, LinesGitHubStateSchema } from "../../../shared/lines";
import type { Line } from "../line";
import type { LinesRuntime } from "../runtime";
import type { Call, Reply } from "./api";
import { GitHubApp } from "./app";
import { Cards } from "./cards";
import { Comments } from "./comments";
import { checkFailed, comment, conflicted, labelled, opened, unlabelled } from "./events";
import { type Owner, owners, repoOfProject } from "./owner";
import { needs } from "./permissions";
import { Poller } from "./poll";
import { Progress } from "./progress";
import { Comment, Delivery, Pull } from "./schemas";

/** Where the turn of a line began: the issue or pull request, and what the person's authority covers there. */
export interface Origin {
  repo: string;
  number: number;
  /** The event traces back to the person: their own account, their label, or their pull request. */
  person: boolean;
  /** The line may answer on this issue or pull request. */
  reply: boolean;
  /** Public triage is on for this issue: labels need no approval. */
  triage?: boolean;
}

const LABEL = "flecten";

/** GitHub as a channel of Lines: one personal App, webhooks on a server, polling elsewhere. */
export class GitHub {
  readonly app;
  readonly comments = new Comments(this);
  readonly progress = new Progress(this);
  readonly cards = new Cards(this);
  readonly poller = new Poller(this);
  /** Turn origins by the dedupe key of the event that started the turn. */
  readonly origins = new Map<string, Origin>();
  private map = new Map<string, Owner>();
  private mapAt = 0;

  constructor(readonly home: LinesRuntime) {
    this.app = new GitHubApp(home);
  }

  init() {
    return this.app.init();
  }
  start() {
    this.poller.start();
  }
  stop() {
    this.poller.stop();
    this.app.stop();
  }

  /** Repositories and the line that answers for each; read again when older than half a minute. */
  async owners(force = false) {
    if (force || Date.now() - this.mapAt > 30_000) {
      this.map = await owners(this.home);
      this.mapAt = Date.now();
    }
    return this.map;
  }
  owner(repo: string) {
    return this.map.get(repo);
  }
  /** `repo` when this line answers for it. */
  async ownedRepo(line: Line, repo: string) {
    await this.owners();
    if (this.owner(repo)?.line !== line) throw new Error(`You do not own ${repo} on GitHub.`);
    return repo;
  }
  async repoOfProject(line: Line, project: string) {
    const repo = await repoOfProject(project);
    if (!repo) throw new Error("This project has no GitHub remote.");
    return this.ownedRepo(line, repo);
  }
  originOf(line: Line) {
    const key = line.book.current?.dedupeKey;
    return key ? this.origins.get(key) : undefined;
  }

  /** At most once per id; webhook deliveries and polled events share this. */
  fresh(id: string) {
    const { seen } = this.app.store.data;
    if (seen[id]) return false;
    seen[id] = Date.now();
    return true;
  }

  get(repo: string, path: string, schema: "text", call?: Call): Promise<Reply<string>>;
  get<T>(repo: string, path: string, schema: z.ZodType<T>, call?: Call): Promise<Reply<T>>;
  async get(repo: string, path: string, schema: z.ZodType | "text", call: Call = {}) {
    const token = await this.app.repoToken(repo, call.signal);
    return schema === "text"
      ? this.app.api.send("GET", path, token, "text", call)
      : this.app.api.send("GET", path, token, schema, call);
  }

  /** For what REST cannot do. GraphQL answers 200 with `errors` when it refuses. */
  async graphql<T>(repo: string, query: string, variables: object, schema: z.ZodType<T>) {
    const token = await this.app.repoToken(repo);
    const reply = z.object({
      data: z.unknown(),
      errors: z.array(z.object({ message: z.string() })).optional(),
    });
    const { data } = await this.app.api.send("POST", "/graphql", token, reply, {
      body: { query, variables },
    });
    if (data?.errors?.length) throw new Error(data.errors.map((e) => e.message).join(" "));
    return schema.parse(data?.data);
  }

  defaultBranch(repo: string) {
    return (
      this.app.store.data.installations
        .flatMap((i) => i.repositories)
        .find((r) => r.fullName === repo)?.defaultBranch ?? "main"
    );
  }

  async state(): Promise<LinesGitHubState> {
    const { store } = this.app;
    if (this.app.app && Date.now() - store.data.refreshedAt > 60_000)
      await this.app.refresh().catch(() => undefined);
    const owners = await this.owners(true);
    return LinesGitHubStateSchema.parse({
      connected: !!this.app.app,
      appSlug: this.app.app?.slug,
      botLogin: this.app.app?.botLogin,
      personLogin: this.app.person,
      needs: needs(this),
      installations: store.data.installations.map((i) => ({
        id: i.id,
        account: i.account,
        repositories: i.repositories.map((r) => ({
          fullName: r.fullName,
          lineId: owners.get(r.fullName)?.line.book.line.id ?? null,
          project: owners.get(r.fullName)?.project ?? null,
        })),
      })),
    });
  }

  async login(login: string) {
    this.app.store.data.personLogin = z.string().min(1).max(100).parse(login);
    await this.app.store.save();
    this.home.changed();
  }

  /** Open pull requests of a repository the line owns, for linking one to an Atlas card. */
  async pulls(lineId: string, repo: string) {
    await this.ownedRepo(this.home.find(lineId), repo);
    const { data } = await this.get(
      repo,
      `/repos/${repo}/pulls?state=open&per_page=100`,
      Pull.array(),
    );
    return (data ?? []).map((p) => ({
      repo,
      number: p.number,
      title: p.title,
      url: p.html_url,
      state: "open" as const,
    }));
  }

  /** One comment of a repository the line owns, as context for "Fix in Flecten". */
  async commentOf(lineId: string, repo: string, id: number) {
    await this.ownedRepo(this.home.find(lineId), repo);
    const { data } = await this.get(repo, `/repos/${repo}/issues/comments/${id}`, Comment);
    if (!data) throw new Error("That comment is gone.");
    return { url: data.html_url, author: data.user?.login ?? "unknown", text: data.body };
  }

  /** A task delegated during a GitHub turn reports its progress into that thread's comment. */
  async bind(line: Line, project: string, sessionId: string) {
    const origin = this.originOf(line);
    if (origin)
      await this.progress.bind(project, sessionId, origin.repo, origin.number, line.book.line.id);
  }

  /** A verified webhook delivery. The listener has already checked the signature. */
  async deliver(id: string, event: string, body: string) {
    if (!this.app.app || !this.fresh(`delivery:${id}`)) return;
    const parsed = Delivery.safeParse({ event, payload: JSON.parse(body) });
    if (!parsed.success) return;
    await this.owners();
    const d = parsed.data;
    const repo = d.payload.repository.full_name;
    const person = this.app.person;
    switch (d.event) {
      case "issue_comment":
        if (d.payload.action === "created")
          await comment(this, repo, d.payload.issue.number, d.payload.comment);
        break;
      case "pull_request_review_comment":
        if (d.payload.action === "created")
          await comment(this, repo, d.payload.pull_request.number, d.payload.comment);
        break;
      case "issues": {
        const { action, issue, sender, label } = d.payload;
        if (action === "opened") await opened(this, repo, issue);
        else if (label?.name === LABEL && action === "labeled")
          await labelled(this, repo, issue.number, sender.login, new Date().toISOString());
        else if (label?.name === LABEL && action === "unlabeled")
          await unlabelled(this, repo, issue.number);
        break;
      }
      case "pull_request": {
        const { action, pull_request: pull, sender, label } = d.payload;
        if (action === "opened") await opened(this, repo, pull, pull);
        if (label?.name === LABEL && action === "labeled")
          await labelled(this, repo, pull.number, sender.login, new Date().toISOString());
        else if (label?.name === LABEL && action === "unlabeled")
          await unlabelled(this, repo, pull.number);
        if (
          person &&
          pull.user?.login === person &&
          ["opened", "synchronize", "reopened"].includes(action)
        ) {
          const fresh = (await this.get(repo, `/repos/${repo}/pulls/${pull.number}`, Pull)).data;
          if (fresh) await conflicted(this, repo, fresh);
        }
        break;
      }
      case "check_run": {
        if (d.payload.action !== "completed") break;
        for (const { number } of d.payload.check_run.pull_requests) {
          const pull = (await this.get(repo, `/repos/${repo}/pulls/${number}`, Pull)).data;
          if (pull?.user?.login === person)
            await checkFailed(this, repo, number, d.payload.check_run);
        }
        break;
      }
    }
  }
}
