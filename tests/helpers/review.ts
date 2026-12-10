import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { ReviewRun } from "../../shared/review-run";
import type { ReviewRunnerDeps } from "../../src/app/review/agents";
import type { ReviewService } from "../../src/app/review/service";
import type { SubagentChildRequest, SubagentChildResult } from "../../src/core/subagents/types";
import { emptyUsage } from "../../src/core/types/message";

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

export type ChildReply = (request: SubagentChildRequest) => unknown;

/** A child runner that answers with the JSON `reply` returns and fails when it throws. */
export function fakeChild(reply: ChildReply) {
  const calls: SubagentChildRequest[] = [];
  const runChild = async (request: SubagentChildRequest): Promise<SubagentChildResult> => {
    calls.push(request);
    const answer = await reply(request);
    return { text: JSON.stringify(answer), usage: { ...emptyUsage(), input: 10, output: 5 } };
  };
  return { calls, runChild };
}

export function reviewDeps(
  cwd: string,
  runChild: ReviewRunnerDeps["runChild"],
  sessions: ReviewRunnerDeps["sessions"] = { list: async () => [], read: async () => [] },
  maxConcurrent = 4,
): ReviewRunnerDeps {
  return {
    cwd,
    config: () => ({ provider: "openai", model: "gpt-5", sessions: { maxConcurrent } }),
    runChild,
    sessions,
  };
}

export function pause(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/** Polls a run until it leaves `running`, the way the interface does. */
export async function finishedRun(service: ReviewService, id: string): Promise<ReviewRun> {
  for (let attempt = 0; attempt < 600; attempt += 1) {
    const run = (await service.get(id)).run;
    if (run && run.status !== "running") return run;
    await pause(20);
  }
  throw new Error("The review did not finish in time.");
}
