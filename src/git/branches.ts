import { resolve } from "node:path";
import { type GitBranch, GitBranchSchema } from "../../shared/git";
import { serialized } from "../sandbox/git";
import { mustGit } from "./exec";
import { currentBranch, defaultBranch, gitDirs, selectedRemote } from "./status";

interface BranchRef {
  name: string;
  ref: string;
  remote?: string;
  updatedAt: string;
}

async function branchRefs(cwd: string): Promise<BranchRef[]> {
  const output = await mustGit(cwd, [
    "for-each-ref",
    "--sort=-committerdate",
    "--format=%(refname)%00%(symref)%00%(committerdate:iso-strict)",
    "refs/heads",
    "refs/remotes",
  ]);
  const refs: BranchRef[] = [];
  for (const line of output.split("\n")) {
    const [ref, symref, updatedAt] = line.split("\0");
    if (!ref || symref || updatedAt === undefined) continue;
    if (ref.startsWith("refs/heads/")) {
      refs.push({ ref, name: ref.slice("refs/heads/".length), updatedAt });
    } else if (ref.startsWith("refs/remotes/")) {
      const tracked = ref.slice("refs/remotes/".length);
      const slash = tracked.indexOf("/");
      if (slash > 0)
        refs.push({
          ref,
          remote: tracked.slice(0, slash),
          name: tracked.slice(slash + 1),
          updatedAt,
        });
    }
  }
  return refs;
}

function visibleRefs(refs: BranchRef[], preferred?: string) {
  const selected = new Map<string, BranchRef>();
  for (const ref of refs) {
    const existing = selected.get(ref.name);
    if (!existing || (existing.remote && (!ref.remote || ref.remote === preferred))) {
      selected.set(ref.name, ref);
    }
  }
  return refs.filter((ref) => selected.get(ref.name) === ref);
}

export async function listBranches(cwd: string): Promise<GitBranch[]> {
  const dirs = await gitDirs(cwd);
  if (!dirs) return [];
  const [current, refs, output, top] = await Promise.all([
    currentBranch(cwd),
    branchRefs(cwd),
    mustGit(cwd, ["worktree", "list", "--porcelain", "-z"]),
    mustGit(cwd, ["rev-parse", "--show-toplevel"]),
  ]);
  const { remote } = await selectedRemote(cwd, current);
  const base = await defaultBranch(cwd, dirs.common, remote);
  const worktrees = new Map<string, string>();
  let path: string | undefined;
  for (const field of output.split("\0")) {
    if (field.startsWith("worktree ")) path = field.slice("worktree ".length);
    if (path && field.startsWith("branch ") && resolve(path) !== resolve(top.slice(0, -1))) {
      worktrees.set(field.slice("branch ".length), path);
    }
  }
  return visibleRefs(refs, remote)
    .slice(0, 200)
    .map(({ ref, name, remote: tracking, updatedAt }) => {
      const worktree = worktrees.get(ref);
      return GitBranchSchema.parse({
        name,
        current: !tracking && name === current,
        default: name === base,
        remote: Boolean(tracking),
        updatedAt,
        ...(worktree ? { worktree } : {}),
      });
    });
}

export async function switchBranch(
  cwd: string,
  name: string,
  create = false,
  beforeSwitch?: () => Promise<void>,
): Promise<void> {
  if (name.startsWith("-")) throw new Error("A branch name cannot start with a hyphen.");
  const dirs = await gitDirs(cwd);
  if (!dirs) throw new Error("This folder is not a git repository.");
  await serialized(dirs.common, async () => {
    await beforeSwitch?.();
    const branch = (await mustGit(cwd, ["check-ref-format", "--branch", name])).trimEnd();
    if (create) {
      await mustGit(cwd, ["switch", "-c", branch]);
      return;
    }
    const { remote } = await selectedRemote(cwd, await currentBranch(cwd));
    const target = visibleRefs(await branchRefs(cwd), remote).find((ref) => ref.name === branch);
    if (target?.remote)
      await mustGit(cwd, ["switch", "--track", "--", `${target.remote}/${target.name}`]);
    else await mustGit(cwd, ["switch", "--no-guess", "--", branch]);
  });
}
