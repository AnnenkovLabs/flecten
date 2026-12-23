import { selectedRemote } from "../git/status";
import { gitService } from "./git-service";
import { pullService } from "./pull-service";
import type { SmallTasksRuntime } from "./small-tasks";

type PullDeps = Parameters<typeof pullService>[0];
type Deps = Omit<PullDeps, "gitStatus" | "gitChanged"> & { smallTasks: SmallTasksRuntime };

/**
 * Pull requests need a remote, so only a project with one spends context on the `github` tool.
 * ponytail: read once at startup, a remote added later counts after a restart. Read it in the tool rebuild if that gets in the way.
 */
export async function hasRemote(project: string): Promise<boolean> {
  return selectedRemote(project, null).then(
    (found) => found.hasRemote,
    () => false,
  );
}

/** Git and the pull requests of the project: each asks the other for what it knows. */
export function gitRuntime({ smallTasks, ...deps }: Deps) {
  const pulls: ReturnType<typeof pullService> = pullService({
    ...deps,
    gitStatus: (sessionId) => git.status(sessionId),
    gitChanged: (cwd) => git.changed(cwd),
  });
  const git: ReturnType<typeof gitService> = gitService({
    project: deps.cwd,
    pool: deps.pool,
    pulls,
    generate: smallTasks.generate.bind(smallTasks),
  });
  return { git, pulls };
}
