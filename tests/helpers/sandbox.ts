import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SandboxManager } from "../../src/sandbox/manager";
import { git, tempRepo } from "./review";

/** Git subprocesses in the manager should check out the same LF bytes as the fixtures. */
export async function sandboxRepo(files: Record<string, string>): Promise<string> {
  const repo = await tempRepo(files);
  git(repo, ["config", "--local", "core.autocrlf", "false"]);
  return repo;
}

export interface SandboxFixture {
  /** A repository on `main` with one commit. */
  repo: string;
  /** Temporary home of worktrees and port leases. */
  state: string;
  manager: SandboxManager;
  cleanup(): Promise<void>;
}

/** A repository and a manager whose worktrees and port leases stay in temporary folders. */
export async function sandboxFixture(
  files: Record<string, string> = { "README.md": "hello\n" },
  options: { trusted?: boolean } = {},
): Promise<SandboxFixture> {
  const repo = await sandboxRepo(files);
  const state = await mkdtemp(join(tmpdir(), "flecten-sandbox-state-"));
  const manager = new SandboxManager({
    project: repo,
    root: join(state, "worktrees"),
    ports: join(state, "ports"),
    trusted: () => options.trusted === true,
  });
  return {
    repo,
    state,
    manager,
    cleanup: async () => {
      await rm(state, { recursive: true, force: true });
      await rm(repo, { recursive: true, force: true });
    },
  };
}
