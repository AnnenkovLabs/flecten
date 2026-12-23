import { join } from "node:path";
import type { GitEvent, GitStatus, Pull, PullAct, PullDetail } from "../../shared/git";
import type { HarnessConfig } from "../config/schema";
import type { Event } from "../core/types";
import { type OpenPullInput, PUSH_TIMEOUT, runGitAction } from "../git/actions";
import { gitError, mustGit, run } from "../git/exec";
import { type LocalStatus, readGitState } from "../git/status";
import { access, GitHubFailure, type GitHubRepo } from "../github/api";
import { collectNews } from "../github/news";
import {
  listPulls,
  type PullListOptions,
  pullOfBranch,
  readPull,
  readPullSnapshot,
} from "../github/read";
import {
  act,
  type OpenPullOptions,
  openPull,
  type PullReview,
  type PullUpdate,
  review,
  updatePull,
} from "../github/write";
import { SandboxManager } from "../sandbox/manager";
import { SandboxRegistry } from "../sandbox/registry";
import { projectPaths } from "../store/paths";
import { redact } from "../util/redact";
import type { PullPort } from "./git-service";
import { PullLinks, pullKey } from "./pull-links";
import { PullWatch } from "./pull-watch";
import type { SessionPool } from "./session-pool";

interface Options {
  cwd: string;
  pool: Pick<SessionPool, "activity" | "busy" | "getSessionId" | "send" | "subscribe" | "publish">;
  trusted(): boolean;
  config(): HarnessConfig;
  gitStatus(sessionId?: string): Promise<GitStatus>;
  gitChanged(cwd: string): void;
}

const discoveryTools = new Set(["bash", "terminal", "github"]);
const BRANCH_PULL_TTL = 2 * 60_000;
const BRANCH_PULL_LIMIT = 32;

export function pullService({ cwd, pool, trusted, config, gitStatus, gitChanged }: Options) {
  const listeners = new Set<(event: GitEvent) => void>();
  const links = new PullLinks(cwd, (links) => {
    for (const listener of listeners) listener({ type: "pulls.changed", links });
  });
  const manager = new SandboxManager({ project: cwd, trusted });
  const registry = new SandboxRegistry(join(projectPaths(cwd).flecten, "sandboxes"));
  const lifetime = new AbortController();
  const used = new Set<string>();
  const deleted = new Set<string>();
  const suppressions = new Set<string>();
  const suppressKey = (key: string, sessionId?: string) => JSON.stringify([key, sessionId ?? null]);
  // What GitHub said about a branch head, "no pull request" included: every status asks for it.
  const branchPulls = new Map<string, { at: number; pull: Promise<Pull | null> }>();
  const recheck = () => branchPulls.clear();
  const error = (cause: unknown) =>
    pool.publish({
      type: "error",
      code: "pull_request_failed",
      message: redact(cause instanceof Error ? cause.message : String(cause)),
    });
  const watch = new PullWatch({
    cwd,
    links,
    read: readPullSnapshot,
    trusted,
    error,
    suppressEnd: (sessionId, key) =>
      suppressions.has(suppressKey(key)) || suppressions.has(suppressKey(key, sessionId)),
    busy: async (id) => {
      if (!pool.activity().some((entry) => entry.sessionId === id))
        await pool.send({ type: "status", sessionId: id });
      const entry = pool.activity().find((item) => item.sessionId === id);
      return Boolean(
        pool.busy(id) ||
          entry?.running ||
          entry?.queue ||
          entry?.approvals ||
          entry?.state?.questions?.length,
      );
    },
    send: (command) => pool.send(command),
  });
  const folder = async (sessionId?: string) => {
    const id = sessionId ?? pool.getSessionId();
    return (id ? (await manager.forSession(id))?.path : undefined) ?? cwd;
  };
  const signalFor = (signal?: AbortSignal) =>
    signal ? AbortSignal.any([signal, lifetime.signal]) : lifetime.signal;

  async function local(path: string, signal?: AbortSignal) {
    return (await readGitState(path, { signal: signalFor(signal) })).status;
  }

  function signIn(remote: GitStatus["remote"], hasRemote = remote !== null, signal?: AbortSignal) {
    return access(remote && { ...remote, cwd }, hasRemote, signalFor(signal));
  }

  async function repository(
    status: Awaited<ReturnType<typeof local>>,
    signal?: AbortSignal,
  ): Promise<GitHubRepo> {
    const { remote, hasRemote, cwd } = status;
    const kind = await access(remote && { ...remote, cwd }, hasRemote, signalFor(signal));
    if (kind === "no_remote") throw new GitHubFailure("invalid", "This repository has no remote.");
    if (kind === "no_gh")
      throw new GitHubFailure("auth", "Install the GitHub CLI (gh) to use pull requests.");
    if (kind === "signed_out")
      throw new GitHubFailure("auth", "Sign in with gh auth login to use pull requests.");
    if (kind === "other_host" || !remote)
      throw new GitHubFailure("invalid", "GitHub CLI access is unavailable for this remote.");
    return { cwd, host: remote.host, repo: remote.repo };
  }

  const branchPull = (repo: GitHubRepo, branch: string, signal?: AbortSignal, openOnly?: boolean) =>
    pullOfBranch(
      repo,
      branch,
      (repo.headRepo ?? repo.repo).split("/")[0] ?? "",
      signalFor(signal),
      openOnly,
    );

  async function link(sessionId: string, pull: Pull) {
    recheck();
    if (!deleted.has(sessionId)) await links.link(sessionId, pull);
  }

  async function discover(sessionId: string) {
    if (!trusted() || deleted.has(sessionId)) return;
    const status = await local(await folder(sessionId));
    if (
      !status.branch ||
      status.branch === status.defaultBranch ||
      !status.defaultBranch ||
      (await signIn(status.remote, status.hasRemote)) !== "ready" ||
      !status.remote
    )
      return;
    const pull = await branchPull(
      { cwd: status.cwd, ...status.remote },
      status.branch,
      undefined,
      true,
    );
    if (pull && trusted() && !deleted.has(sessionId)) {
      recheck();
      await links.link(sessionId, pull, true);
    }
  }

  const unsubscribe = pool.subscribe((event: Event) => {
    watch.note(event);
    if (!event.sessionId || !trusted()) return;
    const leaf =
      event.type === "worker.event" || event.type === "subagent.event" ? event.event : event;
    if (leaf.type === "tool.started" && discoveryTools.has(leaf.call.name))
      used.add(event.sessionId);
    if (leaf.type === "session.finished" && used.delete(event.sessionId)) {
      // The run may have opened or merged one with its own commands.
      recheck();
      void discover(event.sessionId).catch((cause) => {
        if (!lifetime.signal.aborted) error(cause);
      });
    }
  });

  async function target(path: string, number?: number, signal?: AbortSignal) {
    const status = await local(path, signal);
    const repo = await repository(status, signal);
    const pull =
      number === undefined && status.branch ? await branchPull(repo, status.branch, signal) : null;
    const targetNumber = number ?? pull?.number;
    if (targetNumber === undefined)
      throw new GitHubFailure("not_found", "This branch has no pull request.");
    return { repo, number: targetNumber };
  }

  async function setWatch(
    sessionId: string,
    repo: GitHubRepo,
    number: number,
    watching: boolean,
    signal?: AbortSignal,
  ) {
    const key = pullKey({ repo: repo.repo, number });
    const existing = (await links.entries()).find(
      (entry) => entry.sessionId === sessionId && entry.key === key,
    )?.link;
    if (existing?.watching === watching && !(existing.pending?.length && !watching))
      return links.list();
    if (deleted.has(sessionId)) return links.list();
    const snapshot =
      watching || !existing ? await readPullSnapshot(repo, number, signalFor(signal)) : undefined;
    if (snapshot) await link(sessionId, snapshot.detail.pull);
    const result = await links.update(sessionId, key, (entry) => ({
      ...entry,
      watching: watching && entry.pull.state === "open",
      seen: snapshot
        ? collectNews(undefined, snapshot.detail, snapshot.viewer, snapshot.associations).seen
        : entry.seen,
      pending: [],
      rounds: 0,
      headAt: undefined,
      unavailable: false,
      generation: crypto.randomUUID(),
      wakeHead: entry.pull.headSha,
    }));
    watch.refresh(sessionId, key);
    return result;
  }

  async function changed(
    repo: GitHubRepo,
    number: number,
    source: { sessionId?: string | undefined },
    operation: () => Promise<PullDetail>,
    ends: boolean,
  ) {
    const key = pullKey({ repo: repo.repo, number });
    const suppression = suppressKey(key, source.sessionId);
    if (ends) suppressions.add(suppression);
    try {
      const detail = await operation();
      for (const entry of (await links.entries()).filter((entry) => entry.key === key)) {
        const suppress =
          ends &&
          detail.pull.state !== "open" &&
          (source.sessionId === undefined || source.sessionId === entry.sessionId);
        await links.update(entry.sessionId, key, (link) => ({
          ...link,
          pull: detail.pull,
          ...(suppress ? { watching: false, pending: [] } : {}),
        }));
      }
      return detail;
    } finally {
      recheck();
      if (ends) suppressions.delete(suppression);
    }
  }

  const service = {
    access: signIn,
    /** The pull request of the branch that is checked out, as the status already read it. */
    async ofBranch(status: LocalStatus) {
      const { branch, cwd, remote } = status;
      if (!branch || !remote || branch === status.defaultBranch) return null;
      const head = await run("git", cwd, ["rev-parse", "--verify", "--quiet", "HEAD"]);
      const key = JSON.stringify([remote.host, remote.repo, branch, head.stdout.trim()]);
      const cached = branchPulls.get(key);
      if (cached && Date.now() - cached.at < BRANCH_PULL_TTL) return cached.pull;
      const pull = repository(status).then((repo) => branchPull(repo, branch));
      const entry = { at: Date.now(), pull };
      branchPulls.delete(key);
      branchPulls.set(key, entry);
      const oldest = branchPulls.keys().next().value;
      if (branchPulls.size > BRANCH_PULL_LIMIT && oldest !== undefined) branchPulls.delete(oldest);
      // A failure is not an answer: the next status asks again.
      pull.catch(() => {
        if (branchPulls.get(key) === entry) branchPulls.delete(key);
      });
      return pull;
    },
    recheck,
    async open(input: OpenPullInput) {
      const status = await local(input.cwd);
      if (!status.branch) throw new Error("Switch to a branch before opening a pull request.");
      return openPull(
        { ...input, repo: await repository(status), head: status.branch },
        lifetime.signal,
      ).finally(recheck);
    },
    link,
    links: () => links.list(),
    async list(input: Omit<PullListOptions, "limit"> & { sessionId?: string | undefined }) {
      return (await service.listAt(await folder(input.sessionId), { ...input, limit: 50 })).pulls;
    },
    async listAt(path: string, input: PullListOptions, signal?: AbortSignal) {
      const repo = await repository(await local(path, signal), signal);
      return { repo, pulls: await listPulls(repo, input, signalFor(signal)) };
    },
    target,
    async get(number: number, sessionId?: string) {
      return readPull(
        (await target(await folder(sessionId), number)).repo,
        number,
        lifetime.signal,
      );
    },
    async act(action: PullAct) {
      const { repo } = await target(await folder(action.sessionId), action.number);
      return service.actAt(repo, action, {});
    },
    actAt(repo: GitHubRepo, action: PullAct, source: { sessionId?: string }, signal?: AbortSignal) {
      return changed(
        repo,
        action.number,
        source,
        () => act(repo, action, signalFor(signal)),
        action.operation === "close" || (action.operation === "merge" && !action.auto),
      );
    },
    updateAt(
      repo: GitHubRepo,
      number: number,
      update: PullUpdate,
      sessionId: string,
      signal: AbortSignal,
    ) {
      return changed(
        repo,
        number,
        { sessionId },
        () => updatePull(repo, number, update, signalFor(signal)),
        update.state === "closed",
      );
    },
    reviewAt(repo: GitHubRepo, number: number, input: PullReview, signal: AbortSignal) {
      return changed(repo, number, {}, () => review(repo, number, input, signalFor(signal)), false);
    },
    async createAt(
      path: string,
      sessionId: string,
      input: Pick<OpenPullOptions, "title" | "body" | "draft"> & {
        base: string | undefined;
      },
      signal: AbortSignal,
    ) {
      signal = signalFor(signal);
      const status = await local(path, signal);
      const repo = await repository(status, signal);
      const base = input.base ?? status.defaultBranch;
      if (!base) throw new Error("The default branch could not be found.");
      if (!status.branch || status.branch === base)
        throw new Error("A pull request needs its own branch.");
      const sandbox = await manager.forSession(sessionId);
      const pushed = await runGitAction(
        {
          type: "git.run",
          action: "push",
          actionId: crypto.randomUUID(),
          expectedBranch: status.branch,
        },
        {
          cwd: path,
          signal,
          progress: () => undefined,
          generate: async () => {
            throw new Error("Push does not generate text.");
          },
          openPull: (input) => service.open(input),
          ...(sandbox?.path === path
            ? {
                sandbox: {
                  id: sandbox.id,
                  rename: (branch: string) => registry.save({ ...sandbox, branch }),
                },
              }
            : {}),
        },
      );
      gitChanged(path);
      const result = await openPull(
        { ...input, base, cwd: path, repo, head: pushed.branch ?? status.branch },
        signal,
      ).finally(recheck);
      await link(sessionId, result.pull);
      return result;
    },
    async linkNumber(sessionId: string, number: number) {
      await link(sessionId, (await service.get(number, sessionId)).pull);
      return links.list();
    },
    async unlink(sessionId: string, number: number) {
      const entry = (await links.entries()).find(
        (entry) => entry.sessionId === sessionId && entry.link.pull.number === number,
      );
      return entry ? links.unlink(sessionId, entry.key) : links.list();
    },
    async watch(sessionId: string, number: number, watching: boolean) {
      const { repo } = await target(await folder(sessionId), number);
      return setWatch(sessionId, repo, number, watching);
    },
    setWatch,
    requestStop: (id: string, workerOnly: boolean) => watch.requestStop(id, workerOnly),
    async checkout(number: number, sessionId: string | undefined, worktree: boolean) {
      const path = await folder(sessionId);
      const status = await local(path);
      const repo = await repository(status);
      // No timer over the whole: a new worktree may run its setup for half an hour.
      const { signal } = lifetime;
      const slow = { signal, timeoutMs: PUSH_TIMEOUT };
      const checkout = async (cwd: string, args: string[] = []) => {
        const result = await run(
          "gh",
          cwd,
          ["pr", "checkout", String(number), "--repo", `${repo.host}/${repo.repo}`, ...args],
          slow,
        );
        if (!result.ok) throw gitError(result);
        gitChanged(cwd);
      };
      if (!worktree) {
        const dirty = await mustGit(
          path,
          ["status", "--porcelain=v1", "-z", "--untracked-files=no"],
          { signal },
        );
        if (dirty) throw new Error("Commit or set aside your changes first.");
        await checkout(path);
        return { gitStatus: await gitStatus(sessionId ?? pool.getSessionId()) };
      }
      const { pull } = await readPull(repo, number, signal);
      const id = `s_${crypto.randomUUID()}`;
      const created = await new SandboxManager({
        project: cwd,
        root: config().sandboxes?.root,
        trusted,
      }).create({ owner: { kind: "chat", label: `PR #${number}`, sessionId: id } });
      try {
        await checkout(created.path, ["--branch", created.branch, "--force"]);
        const remote = status.remote!.name;
        const baseRef = `refs/remotes/${remote}/${pull.base}`;
        await mustGit(
          created.path,
          ["fetch", "--no-tags", "--", remote, `+refs/heads/${pull.base}:${baseRef}`],
          slow,
        );
        const base = (
          await mustGit(created.path, ["merge-base", "HEAD", baseRef], { signal })
        ).trim();
        const { copied: _copied, ...record } = created;
        await registry.save({ ...record, base });
        const result = await gitStatus(id);
        await link(id, pull);
        return { sessionId: id, gitStatus: result };
      } catch (cause) {
        await manager.remove(created.id, { force: true });
        throw cause;
      }
    },
    async forget(id: string) {
      deleted.add(id);
      used.delete(id);
      await links.forget(id);
    },
    subscribe(listener: (event: GitEvent) => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async dispose() {
      lifetime.abort();
      unsubscribe();
      await watch.dispose();
      await links.settled();
      listeners.clear();
    },
  } satisfies PullPort & Record<string, unknown>;
  return service;
}
