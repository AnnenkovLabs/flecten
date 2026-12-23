import { randomBytes } from "node:crypto";
import { mkdtemp, open, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { z } from "zod";
import commitPrompt from "../../prompts/commit-message.md" with { type: "text" };
import pullPrompt from "../../prompts/pull-request-text.md" with { type: "text" };
import type { GitFile } from "../../shared/git";
import { redact } from "../util/redact";
import { selectedFiles, stageFiles } from "./commit";
import { mustGit, type RunOptions, run } from "./exec";

export type Generate = (system: string, content: string, signal?: AbortSignal) => Promise<string>;

interface WritingInput {
  cwd: string;
  generate: Generate;
  signal?: AbortSignal | undefined;
}

const STAT_LIMIT = 6000;
const DIFF_LIMIT = 40_000;
const DIFF_FLAGS = ["--no-ext-diff", "--no-textconv", "--no-color", "--find-renames"];
const TextSchema = z.string().trim().min(1);

function splitReply(reply: string) {
  const lines = TextSchema.parse(reply).split("\n");
  let fence = "";
  for (const char of lines[0] ?? "") {
    if (char !== "`") break;
    fence += char;
  }
  if (fence.length >= 3 && lines.at(-1)?.trim() === fence) {
    lines.shift();
    lines.pop();
  }
  const compact = lines.join("\n").trim().split("\n");
  return { title: TextSchema.parse(compact[0]), body: compact.slice(1).join("\n").trim() };
}

function diffSection(diff: string) {
  const text = redact(diff).slice(0, DIFF_LIMIT).trimEnd();
  let length = 3;
  let consecutive = 0;
  for (const char of text) {
    consecutive = char === "`" ? consecutive + 1 : 0;
    length = Math.max(length, consecutive + 1);
  }
  const fence = "`".repeat(length);
  return `# Diff\n\n${fence}diff\n${text}\n${fence}`;
}

async function patch(cwd: string, range: readonly string[], options: RunOptions) {
  return Promise.all([
    mustGit(cwd, ["diff", ...DIFF_FLAGS, "--stat", ...range, "--"], options),
    mustGit(cwd, ["diff", ...DIFF_FLAGS, ...range, "--"], options),
  ]);
}

export async function commitMessage(
  input: WritingInput & {
    branch: string | null;
    files: readonly GitFile[];
    paths?: readonly string[];
  },
): Promise<{ message: string; written: boolean }> {
  const { cwd, branch, generate, signal } = input;
  const files = selectedFiles(input);
  const fallback =
    files.length === 1
      ? `Update ${redact(basename(files[0]!.path))}`
      : `Update ${files.length} files`;
  signal?.throwIfAborted();
  const work = await mkdtemp(join(tmpdir(), "flecten-message-"));
  try {
    const options = { signal, env: { GIT_INDEX_FILE: join(work, "index") } };
    const recent = await run("git", cwd, ["log", "-10", "--format=%s", "HEAD"], { signal });
    await mustGit(cwd, ["read-tree", recent.ok ? "HEAD" : "--empty"], options);
    await stageFiles(cwd, files, options);
    const [stat, diff] = await patch(cwd, ["--cached"], options);
    const content = [
      `# Branch\n\n${redact(branch ?? "Detached HEAD")}`,
      `# Recent commits\n\n${redact(recent.stdout).trimEnd()}`,
      `# Changed files\n\n${redact(stat).slice(0, STAT_LIMIT).trimEnd()}`,
      diffSection(diff),
    ].join("\n\n");
    const { title, body } = splitReply(await generate(commitPrompt, content, signal));
    const message = [title.slice(0, 72).trimEnd(), body].filter(Boolean).join("\n\n");
    return { message, written: true };
  } catch {
    signal?.throwIfAborted();
    return { message: fallback, written: false };
  } finally {
    await rm(work, { recursive: true, force: true });
  }
}

async function pullTemplate(cwd: string) {
  for (const path of [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
  ]) {
    const file = await open(join(cwd, path), "r").catch(() => undefined);
    if (!file) continue;
    try {
      const buffer = Buffer.alloc(32_000);
      const { bytesRead } = await file.read(buffer);
      return redact(buffer.toString("utf8", 0, bytesRead)).slice(0, 8000);
    } finally {
      await file.close();
    }
  }
  return undefined;
}

export async function pullText(
  input: WritingInput & {
    base: string;
    head: string;
    baseRef?: string;
  },
): Promise<{ title: string; body: string; written: boolean }> {
  const { cwd, base, head, baseRef = base, generate, signal } = input;
  const options = { signal };
  const range = `${baseRef}...HEAD`;
  const commits = await run("git", cwd, ["log", "--format=%s", `${baseRef}..HEAD`, "--"], options);
  const subjects = redact(commits.stdout).trimEnd().split("\n").filter(Boolean);
  try {
    const [[stat, diff], log, template] = await Promise.all([
      patch(cwd, [range], options),
      mustGit(cwd, ["log", "--format=%B", `${baseRef}..HEAD`, "--"], options),
      pullTemplate(cwd),
    ]);
    const content = [
      `# Base and head\n\nBase: ${redact(base)}\nHead: ${redact(head)}`,
      `# Commits\n\n${redact(log).slice(0, 12_000).trimEnd()}`,
      `# Changed files\n\n${redact(stat).slice(0, STAT_LIMIT).trimEnd()}`,
      diffSection(diff),
      ...(template === undefined ? [] : [`# Pull request template\n\n${template}`]),
    ].join("\n\n");
    return { ...splitReply(await generate(pullPrompt, content, signal)), written: true };
  } catch {
    signal?.throwIfAborted();
    return {
      title: subjects.length === 1 ? subjects[0]! : redact(head),
      body: subjects.map((subject) => `- ${subject}`).join("\n"),
      written: false,
    };
  }
}

export function branchName(message: string, existing: ReadonlySet<string> = new Set()): string {
  const subject = message.split("\n", 1)[0]?.toLowerCase() ?? "";
  let slug = "";
  let sawSeparator = false;
  for (const char of subject) {
    if ((char >= "a" && char <= "z") || (char >= "0" && char <= "9")) {
      slug += sawSeparator ? `-${char}` : char;
      sawSeparator = false;
    } else {
      sawSeparator = slug.length > 0;
    }
  }
  slug = slug.slice(0, 48);
  if (slug.endsWith("-")) slug = slug.slice(0, -1);
  if (slug.length < 3) slug = `change-${randomBytes(3).toString("hex")}`;
  const base = `flecten/${slug}`;
  let name = base;
  for (let suffix = 2; existing.has(name); suffix++) name = `${base}-${suffix}`;
  return name;
}
