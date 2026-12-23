import { join } from "node:path";
import {
  type GitEvent,
  type GitHubAccess,
  type GitRun,
  type GitStatus,
  GitStatusSchema,
  type Pull,
} from "../../shared/git";
import { type OpenPullInput, runGitAction } from "../git/actions";
import { listBranches, switchBranch } from "../git/branches";
import { run } from "../git/exec";
import { currentBranch, gitDirs, type LocalStatus, readGit, selectedRemote } from "../git/status";
import { watchGit } from "../git/watch";
import { SandboxManager } from "../sandbox/manager";
import { type SandboxRecord, SandboxRegistry } from "../sandbox/registry";
import { projectPaths } from "../store/paths";
import { canonicalPath } from "../util/canonical-path";
import type { SessionPool } from "./session-pool";

export interface PullPort {
  access(remote: GitStatus["remote"]): Promise<GitHubAccess>;
  ofBranch(status: LocalStatus): Promise<Pull | null>;
  /** Drops what is remembered about pull requests: a Git action may have changed it. */
  recheck(): void;
  open(input: OpenPullInput): Promise<{ pull: Pull; opened: boolean }>;
  link(sessionId: string, pull: Pull): Promise<void>;
}

interface GitServiceDeps {
  project: string;
  pool: Pick<SessionPool, "activity" | "subscribe">;
  pulls: PullPort;
  generate(
    system: string,
    content: string,
    options?: {
      signal?: AbortSignal | undefined;
      sessionId?: string | undefined;
    },
  ): Promise<string>;
}

const MAX_WATCHES = 8;
const FETCH_INTERVAL = 45_000;

export function gitService({ project, pool, pulls, generate }: GitServiceDeps) {
  const manager = new SandboxManager({ project });
  const registry = new SandboxRegistry(join(projectPaths(project).flecten, "sandboxes"));
  const watches = new Map<string, () => void>();
  const actions = new Map<string, { abort: AbortController; task: Promise<unknown> }>();
  const listeners = new Set<(event: GitEvent) => void>();
  const fetched = new Map<string, { at: number; task: Promise<unknown> }>();
  const reading = new Map<string, Promise<LocalStatus>>();
  const lifetime = new AbortController();
  const emit = (event: GitEvent) => {
    for (const listener of listeners) listener(event);
  };
  const changed = (cwd: string) => {
    // A read that started before the change must not answer a call made after it.
    reading.delete(cwd);
    emit({ type: "git.changed", cwd });
  };
  const sandboxFor = (sessionId?: string) =>
    sessionId ? manager.forSession(sessionId) : Promise.resolve(undefined);
  const folder = async (sessionId?: string) => (await sandboxFor(sessionId))?.path ?? project;
  const unsubscribe = pool.subscribe((event) => {
    if (event.type === "session.finished") {
      void folder(event.sessionId).then(changed, () => changed(project));
    }
  });

  function watch(cwd: string) {
    if (watches.has(cwd) || lifetime.signal.aborted) return;
    watches.set(
      cwd,
      watchGit(cwd, () => changed(cwd)),
    );
    if (watches.size <= MAX_WATCHES) return;
    const oldest = watches.keys().next().value;
    if (oldest === undefined) return;
    watches.get(oldest)?.();
    watches.delete(oldest);
  }

  async function fetchRemote(cwd: string) {
    const options = { signal: lifetime.signal };
    const dirs = await gitDirs(cwd, options);
    if (!dirs) return;
    const cached = fetched.get(dirs.common);
    if (cached && Date.now() - cached.at < FETCH_INTERVAL) {
      await cached.task;
      return;
    }
    const task = (async () => {
      const { remote } = await selectedRemote(cwd, await currentBranch(cwd, options), options);
      if (!remote) return;
      await run("git", cwd, ["fetch", "--quiet", "--no-tags", "--", remote], options);
      reading.delete(cwd);
    })();
    fetched.set(dirs.common, { at: Date.now(), task });
    await task;
  }

  /** Status calls made at the same moment for one folder share one read. */
  function read(cwd: string) {
    let task = reading.get(cwd);
    if (task) return task;
    task = readGit(cwd);
    reading.set(cwd, task);
    const settled = () => {
      if (reading.get(cwd) === task) reading.delete(cwd);
    };
    void task.then(settled, settled);
    return task;
  }

  async function decorate(local: LocalStatus, sandbox: SandboxRecord | undefined, pull?: Pull) {
    if (local.repository) watch(local.cwd);
    const access = local.remote
      ? await pulls.access(local.remote)
      : local.hasRemote
        ? "other_host"
        : "no_remote";
    const branchPull =
      access === "ready" && local.branch && !pull
        ? await pulls.ofBranch(local).catch(() => null)
        : null;
    return GitStatusSchema.parse({
      ...local,
      sandbox: sandbox ? { id: sandbox.id, path: sandbox.path } : null,
      access,
      pull: pull ?? branchPull,
    });
  }

  async function status(sessionId?: string, fetch = false): Promise<GitStatus> {
    const sandbox = await sandboxFor(sessionId);
    const cwd = sandbox?.path ?? project;
    if (fetch) await fetchRemote(cwd).catch(() => undefined);
    return decorate(await read(cwd), sandbox);
  }

  async function action(request: GitRun, signal: AbortSignal) {
    const { sessionId } = request;
    const sandbox = request.action === "init" ? undefined : await sandboxFor(sessionId);
    const cwd = sandbox?.path ?? project;
    try {
      const result = await runGitAction(request, {
        cwd,
        signal,
        generate: (system, content, signal) => generate(system, content, { signal, sessionId }),
        progress: (step, line) =>
          emit({
            type: "git.progress",
            actionId: request.actionId,
            step,
            ...(line === undefined ? {} : { line }),
          }),
        openPull: (input) => pulls.open(input),
        ...(sandbox
          ? {
              sandbox: {
                id: sandbox.id,
                rename: async (branch) => {
                  const record = await registry.read(sandbox.id);
                  if (record) await registry.save({ ...record, branch });
                },
              },
            }
          : {}),
      }).finally(() => pulls.recheck());
      if (sessionId && result.pull) {
        const pull = result.pull;
        await pulls.link(sessionId, pull).catch((error: unknown) => {
          const message = error instanceof Error ? error.message : String(error);
          throw new Error(
            `Pull request #${pull.number} is open. Linking it to the chat failed: ${message}`,
            { cause: error },
          );
        });
      }
      return { ...result, status: await decorate(result.status, sandbox, result.pull) };
    } finally {
      changed(cwd);
    }
  }

  return {
    status,
    run(request: GitRun) {
      lifetime.signal.throwIfAborted();
      if (actions.has(request.actionId)) throw new Error("This git action is already running.");
      const abort = new AbortController();
      const task = action(request, abort.signal).finally(() => actions.delete(request.actionId));
      actions.set(request.actionId, { abort, task });
      return task;
    },
    cancel(actionId: string) {
      actions.get(actionId)?.abort.abort();
    },
    async branches(sessionId?: string) {
      return listBranches(await folder(sessionId));
    },
    async switch(sessionId: string | undefined, name: string, create = false) {
      const cwd = await folder(sessionId);
      await switchBranch(cwd, name, create, async () => {
        const path = canonicalPath(cwd);
        const active = pool.activity().filter(({ running }) => running);
        const folders = await Promise.all(active.map((entry) => folder(entry.sessionId)));
        if (folders.some((item) => canonicalPath(item) === path)) {
          throw new Error("Wait for the running task to finish, then switch the branch.");
        }
      });
      changed(cwd);
      return status(sessionId);
    },
    folder,
    changed,
    subscribe(listener: (event: GitEvent) => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async dispose() {
      lifetime.abort();
      unsubscribe();
      for (const stop of watches.values()) stop();
      watches.clear();
      listeners.clear();
      for (const { abort } of actions.values()) abort.abort();
      await Promise.allSettled([...actions.values()].map(({ task }) => task));
    },
  };
}
