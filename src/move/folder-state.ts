import { existsSync } from "node:fs";
import {
  copyFile,
  mkdir,
  readdir,
  readlink,
  realpath,
  rm,
  stat,
  utimes,
  writeFile,
} from "node:fs/promises";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { INCLUDE_FILE } from "../sandbox/include";
import { listCheckouts } from "../sandbox/worktree";
import { canonicalPath } from "../util/canonical-path";
import { MoveError } from "./error";
import { STATE_FOLDERS } from "./folder";
import { type Git, gitIn, line, mustGit, nul, RAW_ATTRIBUTES, tryGit, withEnv } from "./git";

const MAX_FOLDER_FILES = 20_000;

/** A folder whose files git can read: the user's repository, or a temporary one around it. */
export interface Folder {
  git: Git;
  top: string;
  own: boolean;
}

export async function findRepo(path: string, signal: AbortSignal): Promise<Folder | undefined> {
  const found = await tryGit(gitIn(path, signal), ["rev-parse", "--show-toplevel"]);
  if (!found.ok) return undefined;
  const top = canonicalPath(found.stdout.trim());
  return { git: gitIn(top, signal), top, own: true };
}

/** A repository kept in `scratch` whose work tree is a folder without Git. */
export async function shadowFolder(
  path: string,
  scratch: string,
  signal: AbortSignal,
): Promise<Folder> {
  const repo = join(scratch, "folder");
  await mkdir(repo, { recursive: true });
  await mustGit(gitIn(repo, signal), ["init", "--quiet"]);
  const gitDir = join(repo, ".git");
  await mkdir(join(gitDir, "info"), { recursive: true });
  await writeFile(
    join(gitDir, "info", "exclude"),
    `node_modules/\n.env*\n${STATE_FOLDERS.join("\n")}\n`,
  );
  // Plain files travel byte for byte, whatever line endings or filters Git is set up with here.
  await writeFile(join(gitDir, "info", "attributes"), RAW_ATTRIBUTES);
  const top = canonicalPath(path);
  return { git: gitIn(top, signal, { GIT_DIR: gitDir, GIT_WORK_TREE: top }), top, own: false };
}

export const openFolder = async (path: string, scratch: string, signal: AbortSignal) =>
  (await findRepo(path, signal)) ?? shadowFolder(path, scratch, signal);

export async function head(folder: Folder): Promise<string | null> {
  const found = await tryGit(folder.git, ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]);
  return found.ok ? found.stdout.trim() : null;
}

/** The commit that stands for "no history": the same id in every repository. */
export async function rootCommit(folder: Folder): Promise<string> {
  const epoch = "@0 +0000";
  const git = withEnv(folder.git, { GIT_AUTHOR_DATE: epoch, GIT_COMMITTER_DATE: epoch });
  const empty = await line(git, ["mktree"], "");
  return line(git, ["commit-tree", empty, "-m", "flecten: root"]);
}

/** Full name of the branch HEAD points at, born or not; null when it is detached. */
export async function headRef(folder: Folder): Promise<string | null> {
  const found = await tryGit(folder.git, ["symbolic-ref", "--quiet", "HEAD"]);
  return found.ok ? found.stdout.trim() : null;
}

export async function merging(folder: Folder): Promise<boolean> {
  const marks = ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"];
  const paths = await mustGit(folder.git, [
    "rev-parse",
    ...marks.flatMap((name) => ["--git-path", name]),
  ]);
  if (paths.split("\n").some((path) => path && existsSync(resolve(folder.top, path)))) return true;
  return (await mustGit(folder.git, ["ls-files", "-u", "-z"])) !== "";
}

export interface Snapshot {
  /** Tree of the working tree, new files included. */
  work: string;
  /** Tree of the staging area as the user has it. */
  index: string;
  /** Private index that matches `work`, stat data included. */
  indexFile: string;
}

async function privateIndex(folder: Folder, file: string): Promise<Git> {
  await mkdir(dirname(file), { recursive: true });
  await rm(file, { force: true });
  if (folder.own) {
    const source = resolve(
      folder.top,
      await line(folder.git, ["rev-parse", "--git-path", "index"]),
    );
    const info = await stat(source).catch(() => undefined);
    if (info) {
      await copyFile(source, file);
      // git trusts no entry written in the same instant as its index: keep that instant.
      await utimes(file, info.atimeMs / 1000, info.mtimeMs / 1000);
    }
  }
  return withEnv(folder.git, { GIT_INDEX_FILE: file });
}

/** Changes that `git add` would not see: assume-unchanged and skip-worktree files on disk. */
async function clearFlags(folder: Folder, git: Git): Promise<void> {
  const assumed: string[] = [];
  const skipped: string[] = [];
  for (const entry of nul(await mustGit(git, ["ls-files", "-v", "-z"]))) {
    const tag = entry[0] ?? "";
    const assume = tag !== tag.toUpperCase();
    const skip = tag.toUpperCase() === "S";
    if (!assume && !skip) continue;
    const path = entry.slice(2);
    if (!existsSync(join(folder.top, path))) continue;
    if (assume) assumed.push(path);
    if (skip) skipped.push(path);
  }
  for (const [flag, paths] of [
    ["--no-assume-unchanged", assumed],
    ["--no-skip-worktree", skipped],
  ] as const) {
    if (paths.length)
      await mustGit(git, ["update-index", flag, "-z", "--stdin"], `${paths.join("\0")}\0`);
  }
}

/** The folder as it is, taken with a private index: nothing of the user's repository changes. */
export async function snapshot(
  folder: Folder,
  indexFile: string,
  extras: readonly string[] = [],
): Promise<Snapshot> {
  const git = await privateIndex(folder, indexFile);
  const index = await line(git, ["write-tree"]);
  await clearFlags(folder, git);
  const nested: string[] = [];
  if (folder.own) {
    for (const checkout of await listCheckouts(folder)) {
      const inside = relative(folder.top, canonicalPath(checkout.path));
      if (inside && !inside.startsWith("..") && !isAbsolute(inside))
        nested.push(`:(top,exclude,literal)${inside.split(sep).join("/")}`);
    }
  }
  await mustGit(git, [
    "-c",
    "core.sparseCheckout=false",
    "add",
    "-A",
    "--",
    ":/",
    ...STATE_FOLDERS.flatMap((name) => [
      `:(top,exclude,glob)**/${name}`,
      `:(top,exclude,glob)**/${name}/**`,
    ]),
    ...nested,
  ]);
  if (extras.length)
    await mustGit(
      withEnv(git, { GIT_LITERAL_PATHSPECS: "1" }),
      ["add", "-f", "--pathspec-from-file=-", "--pathspec-file-nul"],
      `${extras.join("\0")}\0`,
    );
  const work = await line(git, ["write-tree"]);
  // `read-tree -m -u` takes entries written in the same second for changed ones. An index that
  // claims to be newer keeps the refresh from marking them again.
  const later = Date.now() / 1000 + 2;
  await utimes(indexFile, later, later);
  await mustGit(git, ["update-index", "-q", "--refresh"]);
  return { work, index, indexFile };
}

/** Paths `tree` has that `from` lacks and that are on disk here: ignored files in the way. */
export async function present(folder: Folder, from: string, tree: string): Promise<string[]> {
  const added = await mustGit(folder.git, [
    "diff-tree",
    "-r",
    "-z",
    "--name-only",
    "--no-renames",
    "--diff-filter=A",
    from,
    tree,
  ]);
  return nul(added).filter((path) => existsSync(join(folder.top, path)));
}

/** Gitlinks of the snapshot must be known to a remote of their submodule and unchanged. */
export async function checkSubmodules(folder: Folder, indexFile?: string): Promise<boolean> {
  const git = indexFile ? withEnv(folder.git, { GIT_INDEX_FILE: indexFile }) : folder.git;
  let found = false;
  for (const entry of nul(await mustGit(git, ["ls-files", "-s", "-z"]))) {
    if (!entry.startsWith("160000 ")) continue;
    found = true;
    const tab = entry.indexOf("\t");
    const commit = entry.slice(7, tab).split(" ")[0] ?? "";
    const path = entry.slice(tab + 1);
    const inside = join(folder.top, path);
    // Never checked out here: nothing of it exists only here.
    if (!existsSync(join(inside, ".git"))) continue;
    const sub = gitIn(inside, git.signal);
    const dirty = await mustGit(sub, ["status", "--porcelain", "--ignore-submodules=none"]);
    const remote = await tryGit(sub, [
      "for-each-ref",
      "--count=1",
      `--contains=${commit}`,
      "refs/remotes",
    ]);
    if (dirty || !remote.ok || !remote.stdout)
      throw new MoveError("submodule", `The submodule ${path} has work that exists only here.`);
  }
  return found;
}

/** Ignored files the project lists in `.worktreeinclude`: they travel only on request. */
export async function includable(folder: Folder): Promise<string[]> {
  const include = join(folder.top, INCLUDE_FILE);
  if (!existsSync(include)) return [];
  const listed = nul(
    await mustGit(folder.git, [
      "ls-files",
      "--others",
      "--ignored",
      `--exclude-from=${include}`,
      "-z",
    ]),
  );
  if (!listed.length) return [];
  // Exit code 1 only says that none of the paths is ignored.
  const ignored = await tryGit(
    folder.git,
    ["check-ignore", "-z", "--stdin"],
    `${listed.join("\0")}\0`,
  );
  return nul(ignored.stdout).filter(
    (path) => !path.split("/").some((part) => STATE_FOLDERS.includes(part)),
  );
}

/** Refuses what a folder without Git cannot carry. Answers how many files would travel. */
export async function inspectFolder(folder: Folder): Promise<number> {
  const ignored = new Set(
    nul(
      await mustGit(folder.git, [
        "ls-files",
        "-o",
        "-i",
        "--exclude-standard",
        "--directory",
        "-z",
      ]),
    ).map((path) => (path.endsWith("/") ? path.slice(0, -1) : path)),
  );
  const top = await realpath(folder.top);
  const refuse = (what: string) => new MoveError("folder", what);
  let count = 0;
  const walk = async (inside: string): Promise<void> => {
    folder.git.signal.throwIfAborted();
    for (const entry of await readdir(join(folder.top, inside), { withFileTypes: true })) {
      const path = inside ? `${inside}/${entry.name}` : entry.name;
      if (entry.name === ".git") throw refuse(`${path} is a repository inside the folder.`);
      if (STATE_FOLDERS.includes(entry.name) || ignored.has(path)) continue;
      if (entry.isDirectory()) {
        await walk(path);
        continue;
      }
      if (entry.isSymbolicLink()) {
        const link = join(top, path);
        const target = await realpath(link).catch(async () =>
          resolve(dirname(link), await readlink(link)),
        );
        const out = relative(top, target);
        if (out.startsWith("..") || isAbsolute(out))
          throw refuse(`${path} links outside the folder.`);
      } else if (!entry.isFile()) throw refuse(`${path} is not a regular file.`);
      count += 1;
      if (count > MAX_FOLDER_FILES)
        throw refuse(`The folder has more than ${MAX_FOLDER_FILES} files.`);
    }
  };
  await walk("");
  return count;
}
