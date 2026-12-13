import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SandboxManager } from "../../src/sandbox/manager";
import { tempRepo } from "./review";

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
  const repo = await tempRepo(files);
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
