// Fixture folders and Git repositories of tests.
import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

const SETTINGS = [
  "-c",
  "user.name=Reviewer",
  "-c",
  "user.email=reviewer@example.com",
  "-c",
  "commit.gpgsign=false",
  "-c",
  "core.autocrlf=false",
];

/** Runs git in a fixture repository. `date` fixes the commit time, so tag order is stable. */
export function git(cwd: string, args: readonly string[], date?: string): string {
  const env = date
    ? { ...process.env, GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date }
    : process.env;
  return execFileSync("git", [...SETTINGS, ...args], {
    cwd,
    env,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  }).trim();
}

export async function writeFiles(cwd: string, files: Record<string, string>): Promise<void> {
  for (const [path, text] of Object.entries(files)) {
    await mkdir(dirname(join(cwd, path)), { recursive: true });
    await writeFile(join(cwd, path), text);
  }
}

export async function tempProject(files: Record<string, string> = {}): Promise<string> {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-review-"));
  await writeFiles(cwd, files);
  return cwd;
}

export function commitAll(cwd: string, message: string, date?: string): void {
  git(cwd, ["add", "--all"]);
  git(cwd, ["commit", "--quiet", "--message", message], date);
}

/** A repository on branch `main` with one commit that holds `files`. */
export async function tempRepo(files: Record<string, string>, date?: string): Promise<string> {
  const cwd = await tempProject(files);
  git(cwd, ["init", "--quiet"]);
  git(cwd, ["symbolic-ref", "HEAD", "refs/heads/main"]);
  commitAll(cwd, "initial", date);
  return cwd;
}
