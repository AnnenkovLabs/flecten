import { copyFile, lstat, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import type { GitFile } from "../../shared/git";
import { redact } from "../util/redact";
import { gitError, mustGit, type RunOptions, run } from "./exec";
import { gitOperation } from "./status";

interface Selection {
  files: readonly GitFile[];
  paths?: readonly string[];
}

interface CommitInput extends Selection {
  cwd: string;
  message: string;
  signal?: AbortSignal;
  onLine?: (line: string) => void;
}

const PATHSPEC = ["--pathspec-from-file=-", "--pathspec-file-nul"];
const TIMEOUT = 10 * 60_000;

export function selectedFiles({ files, paths }: Selection): readonly GitFile[] {
  if (!paths) return files;
  const changes = new Map(files.map((file) => [file.path, file]));
  return [...new Set(paths)].map((path) => {
    const file = changes.get(path);
    if (!file) throw new Error(`${redact(path)} no longer has changes. Refresh and try again.`);
    return file;
  });
}

function pathsOf(files: readonly GitFile[]): string[] {
  const paths = new Set<string>();
  for (const file of files) {
    paths.add(file.path);
    if (file.original) paths.add(file.original);
  }
  return [...paths];
}

function pathspec(paths: readonly string[]) {
  return paths.map((path) => `${path}\0`).join("");
}

export async function stageFiles(cwd: string, files: readonly GitFile[], options: RunOptions) {
  if (files.length === 0) return;
  // Git add rejects a missing path that was already removed from the index.
  const indexed = new Set(
    (await mustGit(cwd, ["ls-files", "--cached", "-z"], options)).split("\0"),
  );
  const paths = pathsOf(files);
  const present = await Promise.all(
    paths.map(
      (path) =>
        indexed.has(path) ||
        lstat(join(cwd, path)).then(
          () => true,
          (error: NodeJS.ErrnoException) => {
            if (error.code === "ENOENT" || error.code === "ENOTDIR") return false;
            throw error;
          },
        ),
    ),
  );
  const toStage = paths.filter((_path, i) => present[i]);
  if (toStage.length === 0) return;
  await mustGit(cwd, ["--literal-pathspecs", "add", "-A", ...PATHSPEC], {
    ...options,
    input: pathspec(toStage),
  });
}

export async function commitFiles(input: CommitInput): Promise<{ sha: string; subject: string }> {
  const { cwd, message, signal, onLine } = input;
  const files = selectedFiles(input);
  const options = { signal, onLine, timeoutMs: TIMEOUT };
  const index = (
    await mustGit(cwd, ["rev-parse", "--path-format=absolute", "--git-path", "index"], options)
  ).slice(0, -1);
  const work = await mkdtemp(join(dirname(index), "flecten-commit-"));
  const backup = join(work, "index");
  const messageFile = join(work, "message");
  try {
    const saved = await copyFile(index, backup).then(
      () => true,
      (error: NodeJS.ErrnoException) => {
        if (error.code === "ENOENT") return false;
        throw error;
      },
    );
    await writeFile(messageFile, message, { mode: 0o600 });
    const gitDir = (await mustGit(cwd, ["rev-parse", "--absolute-git-dir"], options)).slice(0, -1);
    const operation = await gitOperation(gitDir);
    const wholeIndex =
      operation === "merge" || operation === "cherry-pick" || operation === "revert";
    if (!wholeIndex && files.length === 0) throw new Error("There are no changes to commit.");
    try {
      await stageFiles(cwd, files, options);
      const result = await run(
        "git",
        cwd,
        [
          "--literal-pathspecs",
          "commit",
          `--file=${messageFile}`,
          ...(wholeIndex ? [] : ["--only", ...PATHSPEC]),
        ],
        { ...options, input: wholeIndex ? undefined : pathspec(pathsOf(files)) },
      );
      if (!result.ok) throw gitError({ ...result, stderr: result.stderr || result.stdout });
    } catch (error) {
      if (saved) await rename(backup, index);
      else await rm(index, { force: true });
      throw error;
    }
    const output = await mustGit(cwd, ["log", "-1", "--format=%H%n%s", "HEAD"]);
    const [sha = "", subject = ""] = output.split("\n");
    return { sha, subject };
  } finally {
    await rm(work, { recursive: true, force: true });
  }
}
