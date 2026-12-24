import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { lstat, readdir, readFile, readlink, rm, symlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { MoveLanded } from "../../shared/moves";
import { SandboxManager } from "../../src/sandbox/manager";
import { chat, computer, git, isolate, move, moveId, SESSION, state, temp } from "../helpers/move";

isolate();

const read = (folder: string, name: string) => readFile(join(folder, name), "utf8");
const branch = (folder: string) => git(folder, "rev-parse", "--abbrev-ref", "HEAD").trim();

/** A repository with these files in one commit, and a clone of it, each with its runtime. */
async function pair(files: Record<string, string>, init: string[] = []) {
  const a = await temp("a");
  git(a, "init", "-q", "-b", "main", ...init);
  for (const [name, text] of Object.entries(files)) await writeFile(join(a, name), text);
  git(a, "add", "-A", "--sparse");
  git(a, "commit", "-qm", "first");
  const b = await temp("b");
  git(b, "clone", "-q", a, ".");
  return { a, b };
}

async function computers(folders: { a: string; b: string }) {
  const [a, b] = [await computer(folders.a), await computer(folders.b)];
  await chat(a.project);
  return { a, b };
}

/** There and back with nothing done in between: both ends hold what the start held. */
async function roundTrip(folders: { a: string; b: string }) {
  const { a, b } = await computers(folders);
  const before = state(a.project);
  const there = await move(a, b);
  expect(state(there.folder)).toEqual(before);
  const back = await move(b, a);
  expect(back).toMatchObject({ place: "returned", folder: a.project });
  expect(state(a.project)).toEqual(before);
  return { a, b, there, back };
}

/** A submodule of `a`, checked out from a repository of its own. */
async function withSubmodule() {
  const library = await temp("library");
  git(library, "init", "-q", "-b", "main");
  await writeFile(join(library, "lib.txt"), "lib\n");
  git(library, "add", "-A");
  git(library, "commit", "-qm", "lib");
  const a = await temp("a");
  git(a, "init", "-q", "-b", "main");
  git(a, "-c", "protocol.file.allow=always", "submodule", "add", "-q", library, "lib");
  git(a, "commit", "-qm", "first");
  const b = await temp("b");
  git(b, "clone", "-q", a, ".");
  return { a, b };
}

test("a clean submodule travels as the commit it points at", async () => {
  const folders = await withSubmodule();
  await writeFile(join(folders.a, "note"), "n\n");
  const { a, b } = await computers(folders);

  const there = await move(a, b);
  expect(git(there.folder, "ls-files", "-s", "lib")).toBe(git(a.project, "ls-files", "-s", "lib"));
  await move(b, a);

  expect(await read(a.project, "lib/lib.txt")).toBe("lib\n");
  expect(await read(a.project, "note")).toBe("n\n");
  expect(branch(a.project)).toBe("main");
}, 60_000);

test("a submodule with a commit that exists only here keeps the chat here", async () => {
  const folders = await withSubmodule();
  const inside = join(folders.a, "lib");
  await writeFile(join(inside, "lib.txt"), "changed\n");
  git(inside, "commit", "-qam", "only here");
  const { a } = await computers(folders);

  await expect(
    a.call("chat.move.pack", {
      sessionId: SESSION,
      moveId: moveId(),
      known: [],
      to: { location: null, name: "there" },
    }),
  ).rejects.toMatchObject({ code: "submodule" });
  expect(await read(a.project, "lib/lib.txt")).toBe("changed\n");
}, 60_000);

/** Hosted runners set git-lfs up for the whole system, which no test may switch off. */
const systemLfs =
  spawnSync("git", ["config", "--system", "--get", "filter.lfs.clean"]).status === 0;

test.skipIf(systemLfs)(
  "an LFS pointer travels as it is where git-lfs is not set up",
  async () => {
    const config = process.env.GIT_CONFIG_GLOBAL;
    process.env.GIT_CONFIG_GLOBAL = "/dev/null";
    try {
      const pointer = `version https://git-lfs.github.com/spec/v1\noid sha256:${"a".repeat(64)}\nsize 5\n`;
      const folders = await pair({
        ".gitattributes": "*.bin filter=lfs -text\n",
        "old.bin": pointer,
      });
      await writeFile(join(folders.a, "new.bin"), pointer);
      await roundTrip(folders);
      expect(await read(folders.a, "new.bin")).toBe(pointer);
    } finally {
      if (config === undefined) delete process.env.GIT_CONFIG_GLOBAL;
      else process.env.GIT_CONFIG_GLOBAL = config;
    }
  },
  60_000,
);

test("an LFS file stays until a remote holds its content", async () => {
  const config = process.env.GIT_CONFIG_GLOBAL;
  process.env.GIT_CONFIG_GLOBAL = "/dev/null";
  try {
    const pointer = `version https://git-lfs.github.com/spec/v1\noid sha256:${"b".repeat(64)}\nsize 5\n`;
    const folders = await pair({ ".gitattributes": "*.bin filter=lfs -text\n" });
    const { a } = await computers(folders);
    git(a.project, "config", "filter.lfs.clean", "cat");
    await writeFile(join(a.project, "new.bin"), pointer);
    const pack = () =>
      a.call("chat.move.pack", {
        sessionId: SESSION,
        moveId: moveId(),
        known: [],
        to: { location: null, name: "there" },
      });
    await expect(pack()).rejects.toThrow("new.bin is in Git LFS and only on this computer.");
    // Held by a remote under another name and no longer at its tip: it is held all the same.
    git(a.project, "add", "new.bin");
    git(a.project, "commit", "-qm", "pointer");
    git(a.project, "mv", "new.bin", "moved.bin");
    git(a.project, "commit", "-qm", "renamed");
    git(a.project, "update-ref", "refs/remotes/origin/main", "HEAD");
    await writeFile(join(a.project, "again.bin"), pointer);
    await pack();
  } finally {
    if (config === undefined) delete process.env.GIT_CONFIG_GLOBAL;
    else process.env.GIT_CONFIG_GLOBAL = config;
  }
}, 60_000);

test("a sparse checkout takes its change there, and back what was done outside it", async () => {
  const a = await temp("a");
  git(a, "init", "-q", "-b", "main");
  git(a, "commit", "-qm", "empty", "--allow-empty");
  for (const folder of ["in", "out"]) {
    await Bun.write(join(a, folder, "file"), `${folder}\n`);
  }
  git(a, "add", "-A");
  git(a, "commit", "-qm", "first");
  const b = await temp("b");
  git(b, "clone", "-q", a, ".");
  git(a, "sparse-checkout", "set", "in");
  await writeFile(join(a, "in", "file"), "changed here\n");
  const computersHere = await computers({ a, b });

  const there = await move(computersHere.a, computersHere.b);
  expect(await read(there.folder, "in/file")).toBe("changed here\n");
  expect(await read(there.folder, "out/file")).toBe("out\n");
  expect(git(there.folder, "status", "--porcelain")).toBe(" M in/file\n");

  await writeFile(join(there.folder, "out", "file"), "changed there\n");
  const back = await move(computersHere.b, computersHere.a);
  expect(back.place).toBe("returned");
  expect(await read(a, "in/file")).toBe("changed here\n");
  expect(await read(a, "out/file")).toBe("changed there\n");
}, 60_000);

test("a detached HEAD comes back detached", async () => {
  const folders = await pair({ one: "1\n" });
  git(folders.a, "checkout", "-q", "--detach");
  await writeFile(join(folders.a, "one"), "changed\n");
  const { a } = await roundTrip(folders);
  expect(branch(a.project)).toBe("HEAD");
}, 60_000);

test("commits made in the copy over there come back to the branch the work was on", async () => {
  const folders = await pair({ one: "1\n" });
  const { a, b } = await computers(folders);
  const there = await move(a, b);
  await writeFile(join(there.folder, "one"), "committed there\n");
  git(there.folder, "commit", "-qam", "there");

  const back = await move(b, a);
  expect(back).toMatchObject({ place: "returned", branch: "main" });
  expect(branch(a.project)).toBe("main");
  expect(git(a.project, "log", "--format=%s").split("\n")[0]).toBe("there");

  // Out and home once more: the same copy over there takes it.
  await writeFile(join(a.project, "one"), "again\n");
  const again = await move(a, b);
  expect(again).toMatchObject({ place: "returned", folder: there.folder });
  expect(await read(there.folder, "one")).toBe("again\n");
  expect((await new SandboxManager({ project: b.project }).list()).length).toBe(1);
}, 60_000);

test("a chat leaves from a sandbox and returns into it", async () => {
  const folders = await pair({ one: "1\n" });
  const { a, b } = await computers(folders);
  const sandbox = await new SandboxManager({ project: a.project }).create({
    owner: { kind: "chat", label: "t", sessionId: SESSION },
  });
  await writeFile(join(sandbox.path, "one"), "in the sandbox\n");
  const main = state(a.project);

  const there = await move(a, b);
  expect(await read(there.folder, "one")).toBe("in the sandbox\n");
  await writeFile(join(there.folder, "one"), "from there\n");
  const back = await move(b, a);

  expect(back).toMatchObject({ place: "returned", folder: sandbox.path });
  expect(await read(sandbox.path, "one")).toBe("from there\n");
  expect(state(a.project)).toEqual(main);
}, 60_000);

test("a branch that moved on over there is left alone", async () => {
  const folders = await pair({ one: "1\n" });
  git(folders.a, "checkout", "-qb", "feature");
  git(folders.b, "checkout", "-qb", "feature");
  await writeFile(join(folders.b, "theirs"), "t\n");
  git(folders.b, "add", "theirs");
  git(folders.b, "commit", "-qm", "theirs");
  git(folders.b, "checkout", "-q", "main");
  const theirs = git(folders.b, "rev-parse", "feature");
  await writeFile(join(folders.a, "one"), "mine\n");
  git(folders.a, "commit", "-qam", "mine");
  const { a, b } = await computers(folders);

  const there = await move(a, b);

  expect(there.branch?.startsWith("flecten/")).toBe(true);
  expect(git(b.project, "rev-parse", "feature")).toBe(theirs);
  expect(await read(there.folder, "one")).toBe("mine\n");
  const back = await move(b, a);
  expect(back).toMatchObject({ place: "returned", branch: "feature" });
  expect(branch(a.project)).toBe("feature");
}, 60_000);

test("a SHA-256 repository travels both ways", async () => {
  const folders = await pair({ one: "1\n" }, ["--object-format=sha256"]);
  await writeFile(join(folders.a, "one"), "changed\n");
  await roundTrip(folders);
}, 60_000);

test("ignored files added by force, symlinks and staged versions arrive as they are", async () => {
  const folders = await pair({ ".gitignore": "*.log\n", one: "1\n", two: "2\n" });
  await writeFile(join(folders.a, "kept.log"), "forced\n");
  git(folders.a, "add", "-f", "kept.log");
  await symlink("one", join(folders.a, "link"));
  await writeFile(join(folders.a, "two"), "staged\n");
  git(folders.a, "add", "two");
  await writeFile(join(folders.a, "two"), "working\n");

  const { there } = await roundTrip(folders);

  for (const folder of [there.folder, folders.a]) {
    expect((await lstat(join(folder, "link"))).isSymbolicLink()).toBe(true);
    expect(await readlink(join(folder, "link"))).toBe("one");
    expect(git(folder, "show", ":two")).toBe("staged\n");
    expect(await read(folder, "two")).toBe("working\n");
    expect(await read(folder, "kept.log")).toBe("forced\n");
  }
}, 60_000);

test("every file deleted stays deleted", async () => {
  const folders = await pair({ one: "1\n", two: "2\n" });
  git(folders.a, "rm", "-q", "one");
  await rm(join(folders.a, "two"));
  const { there } = await roundTrip(folders);
  for (const folder of [there.folder, folders.a]) {
    expect(existsSync(join(folder, "one"))).toBe(false);
    expect(existsSync(join(folder, "two"))).toBe(false);
  }
}, 60_000);

test("names that differ only in case are both kept", async () => {
  const folders = await pair({ Name: "upper\n" });
  await writeFile(join(folders.a, "name"), "lower\n");
  const { a, b } = await computers(folders);

  const there: MoveLanded = await move(a, b);

  const names = (await readdir(there.folder)).filter((name) => name.toLowerCase() === "name");
  // A file system that folds case holds one of the two; the repository still records both.
  if (process.platform === "linux") {
    expect(names.sort()).toEqual(["Name", "name"]);
    expect(await read(there.folder, "Name")).toBe("upper\n");
    expect(await read(there.folder, "name")).toBe("lower\n");
  }
}, 60_000);
