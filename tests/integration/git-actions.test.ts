import { afterEach, describe, expect, setSystemTime, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { GitRun, Pull } from "../../shared/git";
import { runGitAction } from "../../src/git/actions";
import { commitFiles } from "../../src/git/commit";
import { mustGit } from "../../src/git/exec";
import { defaultBranch, gitDirs, readGit } from "../../src/git/status";

const roots: string[] = [];
const git = (cwd: string, ...args: string[]) => mustGit(cwd, args);

async function identity(cwd: string) {
  await git(cwd, "config", "user.name", "Flecten Test");
  await git(cwd, "config", "user.email", "test@example.com");
  await git(cwd, "config", "commit.gpgsign", "false");
  await git(cwd, "config", "core.hooksPath", join(cwd, "hooks"));
}

async function repositories() {
  const root = await mkdtemp(join(tmpdir(), "flecten-git-test-"));
  roots.push(root);
  const cwd = join(root, "checkout");
  const remote = join(root, "remote.git");
  await mkdir(cwd);
  await mkdir(remote);
  await git(cwd, "init", "-b", "main");
  await git(remote, "init", "--bare", "-b", "main");
  await identity(cwd);
  await writeFile(join(cwd, "first.txt"), "first\n");
  await writeFile(join(cwd, "second.txt"), "second\n");
  await git(cwd, "add", "--", "first.txt", "second.txt");
  await git(cwd, "commit", "-m", "Initial commit");
  await git(cwd, "remote", "add", "origin", remote);
  await git(cwd, "push", "-u", "origin", "main");
  return { cwd, remote, root };
}

function command(action: GitRun["action"], values: Partial<GitRun> = {}): GitRun {
  return { type: "git.run", actionId: "test", action, expectedBranch: "main", ...values };
}

function ports(cwd: string) {
  return {
    cwd,
    progress: () => {},
    generate: async () => "Describe the change\n\nThe change is ready for review.",
    openPull: async ({ base, title, draft }: { base: string; title: string; draft: boolean }) => ({
      pull: {
        base,
        title,
        draft,
        number: 1,
        repo: "test/repo",
        url: "https://github.com/test/repo/pull/1",
        head: "flecten/update-first-file",
        headSha: (await git(cwd, "rev-parse", "HEAD")).trim(),
        author: "test",
        state: "open",
        checks: "none",
        review: "none",
        merge: "clean",
        unresolved: 0,
        insertions: 1,
        deletions: 0,
        updatedAt: new Date().toISOString(),
      } satisfies Pull,
      opened: true,
    }),
  };
}

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

describe("chat git actions", () => {
  test("commits selected files and preserves staged and unstaged changes elsewhere", async () => {
    const { cwd } = await repositories();
    await git(cwd, "mv", "--", "first.txt", "renamed first.txt");
    await writeFile(join(cwd, "second.txt"), "staged second\n");
    await git(cwd, "add", "--", "second.txt");
    await writeFile(join(cwd, "second.txt"), "unstaged second\n");
    const staged = await git(cwd, "diff", "--cached", "--", "second.txt");
    const unstaged = await git(cwd, "diff", "--", "second.txt");

    const status = await readGit(cwd);
    await commitFiles({
      cwd,
      files: status.files,
      paths: ["renamed first.txt"],
      message: "Rename first file",
    });

    expect(await git(cwd, "show", "--name-status", "--find-renames", "--format=", "HEAD")).toBe(
      "R100\tfirst.txt\trenamed first.txt\n",
    );
    expect(await git(cwd, "diff", "--cached", "--", "second.txt")).toBe(staged);
    expect(await git(cwd, "diff", "--", "second.txt")).toBe(unstaged);
  });

  test("restores the index when a pre-commit hook fails", async () => {
    const { cwd } = await repositories();
    await mkdir(join(cwd, "hooks"));
    await writeFile(
      join(cwd, "hooks", "pre-commit"),
      "#!/bin/sh\necho 'Rejected by test hook' >&2\nexit 1\n",
      {
        mode: 0o700,
      },
    );
    await writeFile(join(cwd, "first.txt"), "changed first\n");
    await writeFile(join(cwd, "second.txt"), "staged second\n");
    await git(cwd, "add", "--", "second.txt");
    const index = await Bun.file(join(cwd, ".git", "index")).bytes();
    const status = await readGit(cwd);

    await expect(
      commitFiles({ cwd, files: status.files, paths: ["first.txt"], message: "Update first file" }),
    ).rejects.toThrow("Rejected by test hook");
    expect(await Bun.file(join(cwd, ".git", "index")).bytes()).toEqual(index);
  });

  test("commits, pushes and opens a pull request on a new branch while leaving main in place", async () => {
    const { cwd, remote } = await repositories();
    const main = await git(cwd, "rev-parse", "main");
    await writeFile(join(cwd, "first.txt"), "changed first\n");
    const result = await runGitAction(
      command("commit_push_pull", {
        newBranch: true,
        message: "Update first file",
      }),
      ports(cwd),
    );

    expect(result).toMatchObject({
      branch: "flecten/update-first-file",
      createdBranch: "flecten/update-first-file",
      opened: true,
      pushed: true,
      commit: { subject: "Update first file" },
      pull: { title: "Describe the change", base: "main" },
    });
    expect(await git(cwd, "rev-parse", "main")).toBe(main);
    expect(await git(remote, "rev-parse", "main")).toBe(main);
    expect(await git(remote, "rev-parse", "flecten/update-first-file")).toBe(
      `${result.commit?.sha}\n`,
    );
  });

  test("opening a pull request pushes a branch cut from origin/main under its own name", async () => {
    const { cwd, remote } = await repositories();
    const main = await git(remote, "rev-parse", "main");
    await git(cwd, "switch", "-c", "feature", "--track", "origin/main");
    await writeFile(join(cwd, "first.txt"), "changed first\n");
    await git(cwd, "commit", "-am", "Update first file");
    const result = await runGitAction(
      command("open_pull", { expectedBranch: "feature" }),
      ports(cwd),
    );

    expect(result).toMatchObject({ pushed: true, opened: true });
    expect(await git(remote, "rev-parse", "main")).toBe(main);
    expect(await git(remote, "rev-parse", "feature")).toBe(await git(cwd, "rev-parse", "HEAD"));
  });

  test("leaves the branch, index and changes alone when the expected branch has moved", async () => {
    const { cwd } = await repositories();
    await git(cwd, "switch", "-c", "other");
    await writeFile(join(cwd, "first.txt"), "changed first\n");
    const before = await git(cwd, "status", "--porcelain=v2", "--branch");
    const deps = ports(cwd);
    await expect(
      runGitAction(command("commit_push_pull", { newBranch: true }), {
        ...deps,
        progress: () => {
          throw new Error("An action step unexpectedly started");
        },
      }),
    ).rejects.toThrow("The branch changed to other. Check the changes and try again.");
    expect(await git(cwd, "status", "--porcelain=v2", "--branch")).toBe(before);
    expect(await git(cwd, "branch", "--list", "flecten/*")).toBe("");
  });

  test("reports a rejected non-fast-forward push", async () => {
    const { cwd, remote, root } = await repositories();
    const other = join(root, "other");
    await git(root, "clone", "--", remote, other);
    await identity(other);
    await writeFile(join(other, "first.txt"), "from other checkout\n");
    await git(other, "commit", "-am", "Remote change");
    await git(other, "push");
    await writeFile(join(cwd, "second.txt"), "from original checkout\n");
    await git(cwd, "commit", "-am", "Local change");

    await expect(runGitAction(command("push"), ports(cwd))).rejects.toThrow(
      "The remote branch has newer commits. Update first, then push.",
    );
  });

  test("renames a sandbox branch when it is first pushed", async () => {
    const { cwd, remote, root } = await repositories();
    const sandbox = join(root, "worktree");
    const id = "sb_12345678";
    const original = `flecten/${id}`;
    await git(cwd, "worktree", "add", "-b", original, sandbox, "HEAD");
    await writeFile(join(sandbox, "first.txt"), "from worktree\n");
    await git(sandbox, "commit", "-am", "Improve checkout");
    const renamed: string[] = [];

    const result = await runGitAction(command("push", { expectedBranch: original }), {
      ...ports(sandbox),
      sandbox: {
        id,
        rename: async (branch) => {
          renamed.push(branch);
        },
      },
    });

    expect(renamed).toEqual(["flecten/improve-checkout"]);
    expect(result).toMatchObject({
      branch: renamed[0],
      pushed: true,
      status: { hasUpstream: true },
    });
    expect(await git(remote, "rev-parse", "flecten/improve-checkout")).toBe(
      await git(sandbox, "rev-parse", "HEAD"),
    );
  });

  test("reports rename and untracked line counts and excludes internal directories", async () => {
    const { cwd } = await repositories();
    await git(cwd, "mv", "--", "first.txt", "renamed file.txt");
    await writeFile(join(cwd, "untracked.txt"), "one\ntwo");
    await mkdir(join(cwd, "nested", ".flecten"), { recursive: true });
    await writeFile(join(cwd, "nested", ".flecten", "state"), "ignored\n");

    const status = await readGit(cwd);
    expect(status.files).toEqual([
      {
        path: "renamed file.txt",
        original: "first.txt",
        state: "renamed",
        insertions: 0,
        deletions: 0,
      },
      { path: "untracked.txt", state: "added", insertions: 2, deletions: 0 },
    ]);
    expect(status).toMatchObject({ insertions: 2, deletions: 0, truncated: false });
  });

  test("says which texts were filled in because the model did not answer", async () => {
    const { cwd } = await repositories();
    await writeFile(join(cwd, "first.txt"), "changed first\n");
    const silent = {
      ...ports(cwd),
      generate: async () => {
        throw new Error("No model.");
      },
    };
    const result = await runGitAction(command("commit_push_pull", { newBranch: true }), silent);

    expect(result).toMatchObject({
      commit: { subject: "Update first.txt" },
      unwritten: ["commit", "pull"],
    });

    await writeFile(join(cwd, "second.txt"), "changed second\n");
    const written = await runGitAction(
      command("commit", { expectedBranch: result.branch }),
      ports(cwd),
    );
    expect(written.unwritten).toBeUndefined();

    await writeFile(join(cwd, "second.txt"), "changed again\n");
    await git(cwd, "remote", "set-url", "origin", join(cwd, "missing.git"));
    await expect(
      runGitAction(command("commit_push", { expectedBranch: result.branch }), silent),
    ).rejects.toThrow("the commit message was filled in from the file list");
  });

  test("asks an unreachable remote for its default branch again after two minutes", async () => {
    const { cwd, remote } = await repositories();
    await git(remote, "fetch", cwd, "main:develop");
    await git(remote, "symbolic-ref", "HEAD", "refs/heads/develop");
    const { common } = (await gitDirs(cwd))!;
    await git(cwd, "remote", "set-url", "origin", join(cwd, "missing.git"));
    expect(await defaultBranch(cwd, common, "origin")).toBe("main");

    await git(cwd, "remote", "set-url", "origin", remote);
    expect(await defaultBranch(cwd, common, "origin")).toBe("main");
    setSystemTime(Date.now() + 2 * 60_000);
    try {
      expect(await defaultBranch(cwd, common, "origin")).toBe("develop");
    } finally {
      setSystemTime();
    }
  });
});
