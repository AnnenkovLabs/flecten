import { afterEach, describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { chmod, mkdir, readdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { SandboxError } from "../../src/sandbox/error";
import { SandboxManager } from "../../src/sandbox/manager";
import { PORT_BLOCK } from "../../src/sandbox/ports";
import { git, tempProject } from "../helpers/review";
import { type SandboxFixture, sandboxFixture } from "../helpers/sandbox";

const fixtures: SandboxFixture[] = [];
const folders: string[] = [];
const owner = { kind: "subagent", label: "Implement" } as const;

afterEach(async () => {
  await Promise.all(fixtures.splice(0).map((made) => made.cleanup()));
  await Promise.all(folders.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function fixture(files?: Record<string, string>, options?: { trusted?: boolean }) {
  const made = await sandboxFixture(files, options);
  fixtures.push(made);
  return made;
}

async function failure(run: Promise<unknown>): Promise<SandboxError> {
  try {
    await run;
  } catch (error) {
    if (error instanceof SandboxError) return error;
    throw error;
  }
  throw new Error("expected the sandbox operation to fail");
}

function sandboxBranches(repo: string): string {
  return git(repo, ["branch", "--list", "flecten/*"]);
}

describe("sandbox lifecycle", () => {
  test("a sandbox is a worktree on its own branch, cut from the commit the checkout is on", async () => {
    const { repo, manager } = await fixture({ "src/app.ts": "export const a = 1;\n" });
    await writeFile(join(repo, "src/app.ts"), "export const a = 2; // not committed\n");

    const sandbox = await manager.create({ owner });

    expect(sandbox.branch).toBe(`flecten/${sandbox.id}`);
    expect(sandbox.base).toBe(git(repo, ["rev-parse", "HEAD"]));
    expect(git(sandbox.path, ["rev-parse", "--abbrev-ref", "HEAD"])).toBe(sandbox.branch);
    // Uncommitted work of the checkout stays where it is.
    expect(await readFile(join(sandbox.path, "src/app.ts"), "utf8")).toBe("export const a = 1;\n");
    expect(sandbox.port % PORT_BLOCK).toBe(0);
    expect(sandbox.port).toBeGreaterThanOrEqual(4000);
    expect(sandbox.port + PORT_BLOCK).toBeLessThanOrEqual(32_000);
    // The state folder of the harness never shows up in the status of the checkout.
    expect(git(repo, ["status", "--porcelain"])).toBe("M src/app.ts");
    expect(await manager.list()).toEqual([
      {
        id: sandbox.id,
        path: sandbox.path,
        branch: sandbox.branch,
        base: sandbox.base,
        repo: sandbox.repo,
        commonDir: sandbox.commonDir,
        port: sandbox.port,
        createdAt: sandbox.createdAt,
        owner,
        state: "active",
        status: { dirty: 0, commits: 0, files: 0, insertions: 0, deletions: 0 },
      },
    ]);
  });

  test("a sandbox that changed nothing disappears when its work ends", async () => {
    const { repo, state, manager } = await fixture();
    const sandbox = await manager.create({ owner });

    expect(await manager.finish(sandbox.id, "unused")).toEqual({ kept: false });

    expect(existsSync(sandbox.path)).toBe(false);
    expect(sandboxBranches(repo)).toBe("");
    expect(await manager.list()).toEqual([]);
    expect(await readdir(join(state, "ports"))).toEqual([]);
  });

  test("work is committed on the branch, kept from a plain removal and applied to the checkout", async () => {
    const { repo, manager } = await fixture();
    const sandbox = await manager.create({ owner });
    await writeFile(join(sandbox.path, "README.md"), "hello\nsandbox line\n");
    await writeFile(join(sandbox.path, "new.txt"), "new\n");

    const done = await manager.finish(sandbox.id, "flecten(implement): test");

    expect(done).toMatchObject({
      kept: true,
      status: { dirty: 0, commits: 1, files: 2, insertions: 2, deletions: 0 },
    });
    expect(git(repo, ["log", "-1", "--format=%s", sandbox.branch])).toBe(
      "flecten(implement): test",
    );
    expect((await failure(manager.remove(sandbox.id))).code).toBe("has_changes");
    expect(existsSync(sandbox.path)).toBe(true);
    expect(await readFile(join(repo, "README.md"), "utf8")).toBe("hello\n");

    expect(await manager.apply(sandbox.id)).toEqual({ applied: true, files: 2 });

    expect(await readFile(join(repo, "README.md"), "utf8")).toBe("hello\nsandbox line\n");
    expect(await readFile(join(repo, "new.txt"), "utf8")).toBe("new\n");
    // The work arrives as uncommitted changes: the user decides what to commit.
    expect(git(repo, ["rev-list", "--count", "HEAD"])).toBe("1");
    await manager.remove(sandbox.id);
    expect(existsSync(sandbox.path)).toBe(false);
    expect(sandboxBranches(repo)).toBe("");
  });

  test("a patch that does not fit changes nothing in the checkout", async () => {
    const { repo, manager } = await fixture();
    const sandbox = await manager.create({ owner });
    await writeFile(join(sandbox.path, "README.md"), "from the sandbox\n");
    await writeFile(join(sandbox.path, "extra.txt"), "extra\n");
    await writeFile(join(repo, "README.md"), "from the user\n");

    const applied = await manager.apply(sandbox.id);

    expect(applied).toMatchObject({ applied: false, reason: "conflict" });
    expect(await readFile(join(repo, "README.md"), "utf8")).toBe("from the user\n");
    expect(existsSync(join(repo, "extra.txt"))).toBe(false);
    expect(await manager.apply((await manager.create({ owner })).id)).toEqual({
      applied: false,
      reason: "no_changes",
    });
  });

  test("a merged branch may go without force, and force discards work on purpose", async () => {
    const { repo, manager } = await fixture();
    const merged = await manager.create({ owner });
    await writeFile(join(merged.path, "merged.txt"), "merged\n");
    await manager.finish(merged.id, "merged work");
    git(repo, ["merge", "--quiet", merged.branch]);
    await manager.remove(merged.id);
    expect(await readFile(join(repo, "merged.txt"), "utf8")).toBe("merged\n");

    const discarded = await manager.create({ owner });
    await writeFile(join(discarded.path, "draft.txt"), "draft\n");
    expect((await failure(manager.remove(discarded.id))).code).toBe("has_changes");
    await manager.remove(discarded.id, { force: true });

    expect(existsSync(discarded.path)).toBe(false);
    expect(sandboxBranches(repo)).toBe("");
    expect(await manager.list()).toEqual([]);
  });

  test("sandboxes created at the same time do not collide", async () => {
    const { repo, manager } = await fixture();

    const made = await Promise.all([0, 1, 2].map(() => manager.create({ owner })));

    expect(new Set(made.map((sandbox) => sandbox.id)).size).toBe(3);
    expect(new Set(made.map((sandbox) => sandbox.port)).size).toBe(3);
    for (const sandbox of made) expect(existsSync(join(sandbox.path, "README.md"))).toBe(true);
    const trees = git(repo, ["worktree", "list", "--porcelain"])
      .split("\n")
      .filter((line) => line.startsWith("worktree "));
    expect(trees).toHaveLength(4);
  });

  test("a sandbox whose folder was deleted by hand is forgotten, and its branch stays", async () => {
    const { repo, manager } = await fixture();
    const sandbox = await manager.create({ owner });
    await writeFile(join(sandbox.path, "kept.txt"), "kept\n");
    await manager.finish(sandbox.id, "kept work");
    await rm(sandbox.path, { recursive: true, force: true });

    expect(await manager.reconcile()).toBe(1);

    expect(await manager.list()).toEqual([]);
    expect(sandboxBranches(repo)).toContain(sandbox.branch);
    expect((await failure(manager.apply(sandbox.id))).code).toBe("unknown_sandbox");
    expect((await failure(manager.remove("../outside"))).code).toBe("unknown_sandbox");
  });

  test.skipIf(process.platform === "win32")(
    "a failing post-checkout hook does not cost the sandbox",
    async () => {
      const { repo, manager } = await fixture();
      const hook = join(repo, ".git", "hooks", "post-checkout");
      await mkdir(join(repo, ".git", "hooks"), { recursive: true });
      await writeFile(hook, "#!/bin/sh\nexit 1\n");
      await chmod(hook, 0o755);

      const sandbox = await manager.create({ owner });

      expect(await readFile(join(sandbox.path, "README.md"), "utf8")).toBe("hello\n");
    },
  );

  test("a folder without a repository or without a commit cannot have a sandbox", async () => {
    const plain = await tempProject({ "a.txt": "a\n" });
    const empty = await tempProject();
    folders.push(plain, empty);
    git(empty, ["init", "--quiet"]);
    const options = { root: join(plain, "worktrees"), ports: join(plain, "ports") };

    const noRepo = await failure(
      new SandboxManager({ project: plain, ...options }).create({ owner }),
    );
    const noCommit = await failure(
      new SandboxManager({ project: empty, ...options }).create({ owner }),
    );

    expect(noRepo.code).toBe("not_a_repository");
    expect(noCommit.code).toBe("no_commits");
    expect(existsSync(join(plain, "worktrees"))).toBe(false);
  });
});

describe("sandbox contents", () => {
  test("the include list brings ignored files, never tracked ones, other secrets or symlinks", async () => {
    const { repo, manager } = await fixture({
      ".gitignore": ".env\nsecret.key\nlinked.env\n",
      ".worktreeinclude": ".env\nlinked.env\nREADME.md\n",
      "README.md": "hello\n",
    });
    await writeFile(join(repo, ".env"), "TOKEN=1\n");
    await writeFile(join(repo, "secret.key"), "key\n");
    if (process.platform !== "win32") {
      await symlink(join(repo, "secret.key"), join(repo, "linked.env"));
    }

    const sandbox = await manager.create({ owner });

    expect(sandbox.copied).toBe(1);
    expect(await readFile(join(sandbox.path, ".env"), "utf8")).toBe("TOKEN=1\n");
    expect(existsSync(join(sandbox.path, "secret.key"))).toBe(false);
    expect(existsSync(join(sandbox.path, "linked.env"))).toBe(false);
    // Copied files are ignored there too, so they never reach a sandbox commit.
    expect(await manager.finish(sandbox.id, "unused")).toEqual({ kept: false });
  });

  test("setup commands of a trusted project run in the sandbox with its port", async () => {
    const { repo, manager } = await fixture(undefined, { trusted: true });
    await mkdir(join(repo, ".flecten"), { recursive: true });
    await writeFile(
      join(repo, ".flecten", "sandbox.json"),
      JSON.stringify({
        setup: [
          `bun -e "require('fs').writeFileSync('port.txt', process.env.FLECTEN_PORT + ' ' + process.env.PORT)"`,
        ],
      }),
    );

    const sandbox = await manager.create({ owner });

    expect(await readFile(join(sandbox.path, "port.txt"), "utf8")).toBe(
      `${sandbox.port} ${sandbox.port}`,
    );
  });

  test("an untrusted project runs no setup, and a failed setup leaves no sandbox behind", async () => {
    const untrusted = await fixture();
    const trusted = await fixture(undefined, { trusted: true });
    for (const { repo } of [untrusted, trusted]) {
      await mkdir(join(repo, ".flecten"), { recursive: true });
      await writeFile(
        join(repo, ".flecten", "sandbox.json"),
        JSON.stringify({ setup: ['bun -e "console.error(String(6 * 7)); process.exit(3)"'] }),
      );
    }

    const skipped = await untrusted.manager.create({ owner });
    const failed = await failure(trusted.manager.create({ owner }));

    expect(existsSync(skipped.path)).toBe(true);
    expect(failed.code).toBe("setup_failed");
    expect(failed.message).toContain("42");
    expect(await trusted.manager.list()).toEqual([]);
    expect(sandboxBranches(trusted.repo)).toBe("");
    expect(await readdir(join(trusted.state, "ports"))).toEqual([]);

    await writeFile(join(trusted.repo, ".flecten", "sandbox.json"), '{ "setup": "npm ci" }');
    expect((await failure(trusted.manager.create({ owner }))).code).toBe("invalid_config");
    expect(await trusted.manager.list()).toEqual([]);
  });
});
