import type { ReviewPresetKind } from "../../../shared/review";
import type { ReviewPresetIssue } from "../../../shared/review-run";
import { git, gitLine } from "./git";

/** The tree every repository has. A diff against it shows every file as added. */
export const EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

const TAG_PREFIXES = ["release-", "release_", "release", "version-", "version", "v"];
const TAGS_SCANNED = 20;

/** A change resolved to revisions git understands. */
export interface ChangeRange {
  /** Full revision the diff starts from: a commit or the empty tree. */
  base: string;
  /** Full revision the diff ends at. Undefined when it ends at the working tree. */
  head?: string | undefined;
  /** The upstream, the default branch, the release tag or the commit subject. */
  detail?: string | undefined;
  /** Untracked files are part of the change. */
  untracked: boolean;
  commits?: number | undefined;
}

export type PresetResult =
  | { range: ChangeRange; issue?: undefined }
  | { range?: undefined; issue: ReviewPresetIssue; detail?: string | undefined };

function isDigits(text: string): boolean {
  if (text.length === 0 || text.length > 10) return false;
  for (const char of text) {
    if (char < "0" || char > "9") return false;
  }
  return true;
}

/** `v1.2.3`, `1.4`, `release-2.0`: numbers and dots only. Any suffix marks a pre-release. */
export function isReleaseTag(tag: string): boolean {
  let name = tag.trim().toLowerCase();
  const cut = Math.max(name.lastIndexOf("/"), name.lastIndexOf("@"));
  if (cut >= 0) name = name.slice(cut + 1);
  const prefix = TAG_PREFIXES.find((item) => name.startsWith(item));
  if (prefix) name = name.slice(prefix.length);
  const parts = name.split(".");
  return parts.length <= 4 && parts.every((part) => isDigits(part));
}

/** A revision name typed by a person. A leading dash would be read by git as an option. */
export function safeRef(ref: string): boolean {
  if (ref.length === 0 || ref.length > 200 || ref.startsWith("-")) return false;
  for (const char of ref) {
    if (char <= " " || char === "\u007f") return false;
  }
  return true;
}

export async function isGitRepo(cwd: string, signal?: AbortSignal): Promise<boolean> {
  return (await gitLine(cwd, ["rev-parse", "--is-inside-work-tree"], signal)) === "true";
}

/** The full commit a revision names, or undefined when it names nothing. */
export function commitOf(cwd: string, ref: string, signal?: AbortSignal) {
  return gitLine(cwd, ["rev-parse", "--verify", "--quiet", `${ref}^{commit}`], signal);
}

/** A short name of a revision for people. The empty tree has none. */
export async function shortRevision(
  cwd: string,
  revision: string | undefined,
  signal?: AbortSignal,
): Promise<string | undefined> {
  if (!revision || revision === EMPTY_TREE) return undefined;
  return (await gitLine(cwd, ["rev-parse", "--short", revision], signal)) ?? revision.slice(0, 8);
}

async function countCommits(
  cwd: string,
  base: string,
  head: string,
  signal?: AbortSignal,
): Promise<number | undefined> {
  const revisions = base === EMPTY_TREE ? head : `${base}..${head}`;
  const line = await gitLine(cwd, ["rev-list", "--count", revisions], signal);
  const count = Number(line);
  return line !== undefined && Number.isFinite(count) ? count : undefined;
}

async function defaultBranch(cwd: string, signal?: AbortSignal): Promise<string | undefined> {
  const remote = await gitLine(
    cwd,
    ["symbolic-ref", "--short", "--quiet", "refs/remotes/origin/HEAD"],
    signal,
  );
  if (remote) return remote;
  for (const candidate of ["origin/main", "origin/master", "main", "master"]) {
    if (await commitOf(cwd, candidate, signal)) return candidate;
  }
  return undefined;
}

async function treeIsClean(cwd: string, signal?: AbortSignal): Promise<boolean> {
  const status = await git(cwd, ["status", "--porcelain"], { signal, maxBytes: 4096 });
  return status.ok && status.stdout.trim().length === 0;
}

/**
 * The tag "since the last release" starts from: the newest full release reachable from HEAD.
 * A project that only tags pre-releases gets its newest tag. When HEAD is that release and
 * nothing changed since, the release before it is used, so the preset shows what the release
 * brought instead of nothing.
 */
async function releaseTag(
  cwd: string,
  head: string,
  signal?: AbortSignal,
): Promise<string | undefined> {
  // The last sort key is the primary one: newest first, and the higher version on a tie.
  const listed = await git(
    cwd,
    ["tag", "--merged", "HEAD", "--sort=-version:refname", "--sort=-creatordate"],
    { signal, maxBytes: 64 * 1024 },
  );
  if (!listed.ok) return undefined;
  const tags = listed.stdout
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  const releases = tags.filter(isReleaseTag);
  const ordered = (releases.length > 0 ? releases : tags).slice(0, TAGS_SCANNED);
  const newest = ordered[0];
  if (!newest) return undefined;
  if ((await commitOf(cwd, newest, signal)) !== head || !(await treeIsClean(cwd, signal))) {
    return newest;
  }
  for (const tag of ordered.slice(1)) {
    if ((await commitOf(cwd, tag, signal)) !== head) return tag;
  }
  return newest;
}

/** Resolves a preset, or says why it cannot be started in this repository. */
export async function resolvePreset(
  cwd: string,
  kind: ReviewPresetKind,
  signal?: AbortSignal,
): Promise<PresetResult> {
  if (!(await isGitRepo(cwd, signal))) return { issue: "no-git" };
  const head = await commitOf(cwd, "HEAD", signal);
  if (kind === "uncommitted") return { range: { base: head ?? EMPTY_TREE, untracked: true } };
  if (!head) return { issue: "no-commits" };
  if (kind === "last-commit") {
    const parent = await commitOf(cwd, "HEAD~1", signal);
    const subject = await gitLine(cwd, ["log", "-1", "--pretty=%s"], signal);
    return {
      range: { base: parent ?? EMPTY_TREE, head, detail: subject, untracked: false, commits: 1 },
    };
  }
  if (kind === "unpushed") {
    const upstream = await gitLine(
      cwd,
      ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"],
      signal,
    );
    if (!upstream) return { issue: "no-upstream" };
    const base = await gitLine(cwd, ["merge-base", upstream, "HEAD"], signal);
    if (!base) return { issue: "no-upstream" };
    const commits = await countCommits(cwd, base, head, signal);
    return { range: { base, head, detail: upstream, untracked: false, commits } };
  }
  if (kind === "branch") {
    const trunk = await defaultBranch(cwd, signal);
    if (!trunk) return { issue: "no-default-branch" };
    const current = await gitLine(cwd, ["branch", "--show-current"], signal);
    if (current && (trunk === current || trunk.endsWith(`/${current}`))) {
      return { issue: "on-default-branch", detail: trunk };
    }
    const base = await gitLine(cwd, ["merge-base", trunk, "HEAD"], signal);
    if (!base) return { issue: "no-default-branch" };
    const commits = await countCommits(cwd, base, head, signal);
    return { range: { base, detail: trunk, untracked: true, commits } };
  }
  const tag = await releaseTag(cwd, head, signal);
  const base = tag ? await commitOf(cwd, tag, signal) : undefined;
  if (!tag || !base) return { issue: "no-release-tag" };
  const commits = await countCommits(cwd, base, head, signal);
  return { range: { base, detail: tag, untracked: true, commits } };
}

/**
 * Resolves revisions a person typed. One revision is that commit alone. Two revisions, or
 * `a..b` in the first field, are everything `b` has on top of its merge base with `a`.
 */
export async function resolveRange(
  cwd: string,
  from: string,
  to: string | undefined,
  signal?: AbortSignal,
): Promise<ChangeRange> {
  let start = from.trim();
  let end = to?.trim() ?? "";
  const dots = start.indexOf("..");
  if (end.length === 0 && dots > 0) {
    const rest = start.slice(dots + 2);
    end = rest.startsWith(".") ? rest.slice(1) : rest;
    start = start.slice(0, dots);
  }
  if (!safeRef(start) || (end.length > 0 && !safeRef(end))) {
    throw new Error("This revision name cannot be used.");
  }
  const first = await commitOf(cwd, start, signal);
  if (!first) throw new Error(`Unknown revision: ${start}`);
  if (end.length === 0) {
    const parent = await commitOf(cwd, `${first}~1`, signal);
    const subject = await gitLine(cwd, ["log", "-1", "--pretty=%s", first], signal);
    return {
      base: parent ?? EMPTY_TREE,
      head: first,
      detail: subject,
      untracked: false,
      commits: 1,
    };
  }
  const last = await commitOf(cwd, end, signal);
  if (!last) throw new Error(`Unknown revision: ${end}`);
  const base = (await gitLine(cwd, ["merge-base", first, last], signal)) ?? first;
  const commits = await countCommits(cwd, base, last, signal);
  return { base, head: last, detail: `${start}..${end}`, untracked: false, commits };
}
