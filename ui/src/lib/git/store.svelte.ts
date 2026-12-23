import {
  type GitAction,
  type GitBranch,
  GitEventSchema,
  type GitResult,
  type GitRun,
  type GitStatus,
  type GitStep,
  type Pull,
  type PullAct,
  type PullDetail,
  type PullLink,
  type PullLinks,
} from "../../../../shared/git";
import { onAgentEvent } from "../desktop";
import { uniqueId } from "../run-helpers";
import { callGit } from "./api";

export const gitKey = Symbol("git");
const REFRESH_MS = 30_000;

export interface GitHost {
  /** The chat on screen, or null on the start screen. */
  sessionId(): string | null;
  openPull(number: number): void;
  openChat(sessionId: string): void;
  /** Puts text into the composer of the chat; the person sends it. */
  draft(text: string): void;
}

export type GitRunning = { id: string; action: GitAction; step: GitStep | null; line: string };

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Git and pull requests of the chat on screen. */
export class GitStore {
  status = $state<GitStatus | null>(null);
  links = $state<PullLinks>({});
  running = $state<GitRunning | null>(null);
  error = $state("");
  detail = $state<PullDetail | null>(null);
  detailError = $state("");
  acting = $state<PullAct["operation"] | null>(null);
  /** The next new chat works in a worktree of its own. */
  isolated = $state(false);
  preparing = $state(false);
  /** The pull request on screen in the panel, for readers that follow it. */
  shown = $state<number | null>(null);
  #host: GitHost;
  #ticket = 0;
  #detailTicket = 0;
  #peeked = new Map<string, Promise<Pull | null>>();
  /** `shown` read without becoming a dependency of the effect that calls in. */
  #shown: number | null = null;

  constructor(host: GitHost) {
    this.#host = host;
  }

  /** Follows the repository until the returned function is called. */
  start(): () => void {
    const stop = onAgentEvent((event) => {
      if (event.type === "project.changed") this.reset();
      const parsed = GitEventSchema.safeParse(event);
      if (!parsed.success) return;
      const change = parsed.data;
      if (change.type === "pulls.changed") {
        this.links = change.links;
        if (this.#shown !== null) void this.showPull(this.#shown);
      } else if (change.type === "git.progress") {
        if (this.running?.id !== change.actionId) return;
        this.running = { ...this.running, step: change.step, line: change.line ?? "" };
      } else if (!this.status || change.cwd === this.status.cwd) void this.refresh();
    });
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") void this.refresh(true);
    }, REFRESH_MS);
    const focus = () => void this.refresh(true);
    window.addEventListener("focus", focus);
    void this.refresh(true);
    void this.loadLinks();
    return () => {
      stop();
      clearInterval(timer);
      window.removeEventListener("focus", focus);
    };
  }

  reset(): void {
    this.#ticket += 1;
    this.#detailTicket += 1;
    this.#shown = null;
    this.shown = null;
    this.status = null;
    this.#peeked.clear();
    this.links = {};
    this.error = "";
    this.isolated = false;
    this.detail = null;
    this.detailError = "";
    void this.refresh(true);
    void this.loadLinks();
  }

  /** The chat on screen changed: its folder may be a worktree of its own. */
  async refresh(fetch = false): Promise<void> {
    const ticket = ++this.#ticket;
    try {
      const { gitStatus } = await callGit("git.status", { ...this.#chat(), fetch });
      if (ticket !== this.#ticket) return;
      // A failed step belongs to the folder it failed in.
      if (this.status && this.status.cwd !== gitStatus.cwd) this.error = "";
      this.status = gitStatus;
    } catch {
      // The last known state stays; the next event or tick asks again.
    }
  }

  async loadLinks(): Promise<void> {
    try {
      this.links = (await callGit("pulls.links", {})).pullLinks;
    } catch {
      // Links are shown once the runtime answers with pulls.changed.
    }
  }

  linked(sessionId: string): PullLink[] {
    return this.links[sessionId] ?? [];
  }

  /** The pull request a chat is about: an open one first, then the latest. */
  pullOf(sessionId: string): PullLink | undefined {
    const links = this.linked(sessionId);
    return links.findLast((link) => link.pull.state === "open") ?? links.at(-1);
  }

  /** What the panel is about: the pull request on screen, of the branch, else of the chat. */
  get pullNumber(): number | undefined {
    const chat = this.pullOf(this.#host.sessionId() ?? "");
    return this.shown ?? this.status?.pull?.number ?? chat?.pull.number;
  }

  async run(input: Omit<GitRun, "type" | "actionId" | "sessionId" | "expectedBranch">) {
    if (this.running) return null;
    const id = uniqueId("g");
    this.error = "";
    this.running = { id, action: input.action, step: null, line: "" };
    try {
      const { gitResult } = await callGit("git.run", {
        ...input,
        ...this.#chat(),
        actionId: id,
        expectedBranch: this.status?.branch ?? null,
      });
      this.#ticket += 1;
      this.status = gitResult.status;
      return gitResult as GitResult;
    } catch (error) {
      this.error = message(error);
      void this.refresh();
      return null;
    } finally {
      this.running = null;
    }
  }

  async cancel(): Promise<void> {
    if (this.running) await callGit("git.cancel", { actionId: this.running.id });
  }

  async branches(): Promise<GitBranch[]> {
    return (await callGit("git.branches", this.#chat())).branches;
  }

  /** Throws with a sentence for the person when the branch cannot be switched. */
  async switchBranch(branch: string, create = false): Promise<void> {
    const { gitStatus } = await callGit("git.switch", { ...this.#chat(), branch, create });
    this.#ticket += 1;
    this.status = gitStatus;
  }

  async listPulls(involvement: "all" | "authored" | "reviewing", query = ""): Promise<Pull[]> {
    const input = { ...this.#chat(), involvement, ...(query ? { query } : {}) };
    return (await callGit("pulls.list", input)).pulls;
  }

  async checkout(number: number, worktree: boolean): Promise<void> {
    const result = await callGit("pulls.checkout", { ...this.#chat(), number, worktree });
    if (result.sessionId) return this.#host.openChat(result.sessionId);
    this.#ticket += 1;
    this.status = result.gitStatus;
  }

  /** Makes the worktree of a new chat and answers with the id the chat has to start with. */
  async isolate(): Promise<string | null> {
    if (this.preparing) return null;
    this.preparing = true;
    this.error = "";
    try {
      const { sessionId } = await callGit("sandboxes.create", {});
      this.isolated = false;
      return sessionId;
    } catch (error) {
      this.error = message(error);
      return null;
    } finally {
      this.preparing = false;
    }
  }

  /** Where the short references in a pull request's text lead. */
  get repository(): { host: string; repo: string } | undefined {
    return this.status?.remote ?? undefined;
  }

  openPull(number: number): void {
    this.#host.openPull(number);
  }

  /** A pull request of this repository for a glance: a known one, else asked once from GitHub. */
  async peek(number: number): Promise<Pull | null> {
    const repo = this.status?.remote?.repo.toLowerCase();
    const known = [
      this.status?.pull,
      ...Object.values(this.links).flatMap((l) => l.map((i) => i.pull)),
    ];
    const found = known.find((pull) => pull?.number === number && pull.repo.toLowerCase() === repo);
    if (found) return found;
    const key = `${repo}#${number}`;
    const asked =
      this.#peeked.get(key) ??
      callGit("pulls.get", { ...this.#chat(), number }).then(
        ({ pullDetail }) => pullDetail.pull,
        () => null,
      );
    this.#peeked.set(key, asked);
    return asked;
  }

  /** Loads a pull request into the panel; the one already there stays visible meanwhile. */
  async showPull(number: number | null): Promise<void> {
    const ticket = ++this.#detailTicket;
    if (number !== this.#shown) this.detail = null;
    this.#shown = number;
    this.shown = number;
    this.detailError = "";
    if (number === null) return;
    try {
      const { pullDetail } = await callGit("pulls.get", { ...this.#chat(), number });
      if (ticket === this.#detailTicket) this.detail = pullDetail;
    } catch (error) {
      if (ticket === this.#detailTicket) this.detailError = message(error);
    }
  }

  /** Throws with a sentence for the person when GitHub refuses. */
  async act(act: PullAct): Promise<void> {
    const ticket = ++this.#detailTicket;
    this.acting = act.operation;
    try {
      const { pullDetail } = await callGit("pulls.act", { ...act, ...this.#chat() });
      if (ticket === this.#detailTicket) this.detail = pullDetail;
      void this.refresh();
    } finally {
      this.acting = null;
    }
  }

  async watch(number: number, watching: boolean): Promise<void> {
    const sessionId = this.#host.sessionId();
    if (sessionId)
      this.links = (await callGit("pulls.watch", { sessionId, number, watching })).pullLinks;
  }

  async setLinked(number: number, linked: boolean): Promise<void> {
    const sessionId = this.#host.sessionId();
    if (sessionId)
      this.links = (
        await callGit(linked ? "pulls.link" : "pulls.unlink", { sessionId, number })
      ).pullLinks;
  }

  draft(text: string): void {
    this.#host.draft(text);
  }

  #chat(): { sessionId?: string } {
    const sessionId = this.#host.sessionId();
    return sessionId ? { sessionId } : {};
  }
}
