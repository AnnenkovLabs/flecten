import { constants, existsSync } from "node:fs";
import { copyFile, lstat, mkdir } from "node:fs/promises";
import { dirname, join } from "node:path";
import { SandboxError } from "./error";
import { git, nulFields, type Repo, tail } from "./git";

/** Same file name and syntax as Claude Code and Conductor use, so one list serves them all. */
export const INCLUDE_FILE = ".worktreeinclude";
const MAX_FILES = 2000;
const MAX_BYTES = 256 * 1024 * 1024;

/**
 * Copies the files a fresh checkout lacks, such as `.env`: those the include list names and
 * git ignores. Tracked files are already in the worktree and symlinks are never followed.
 * Returns how many files were copied.
 */
export async function copyIncluded(repo: Repo, target: string): Promise<number> {
  const include = join(repo.top, INCLUDE_FILE);
  if (!existsSync(include)) return 0;
  const listed = await git(repo.top, [
    "ls-files",
    "--others",
    "--ignored",
    `--exclude-from=${include}`,
    "-z",
  ]);
  if (!listed.ok) {
    throw new SandboxError(
      "git_failed",
      `${INCLUDE_FILE} could not be used, or it names too many files: ${tail(listed.stderr)}`,
    );
  }
  const candidates = nulFields(listed.stdout);
  if (candidates.length === 0) return 0;
  // Exit code 1 only says that none of the paths is ignored.
  const ignored = await git(repo.top, ["check-ignore", "-z", "--stdin"], {
    input: `${candidates.join("\0")}\0`,
  });
  const allowed = new Set(nulFields(ignored.stdout));
  let copied = 0;
  let bytes = 0;
  for (const relative of candidates) {
    const source = join(repo.top, relative);
    const destination = join(target, relative);
    const info = allowed.has(relative) ? await lstat(source).catch(() => undefined) : undefined;
    if (
      !info?.isFile() ||
      copied >= MAX_FILES ||
      bytes + info.size > MAX_BYTES ||
      existsSync(destination)
    ) {
      continue;
    }
    await mkdir(dirname(destination), { recursive: true });
    // Copy-on-write where the file system has it, a plain copy elsewhere.
    await copyFile(source, destination, constants.COPYFILE_FICLONE);
    copied += 1;
    bytes += info.size;
  }
  return copied;
}
