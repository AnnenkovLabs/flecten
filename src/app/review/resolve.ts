import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { ReviewPresetKind, ReviewTarget } from "../../../shared/review";
import type {
  ReviewNote,
  ReviewOverview,
  ReviewPreset,
  ReviewSessionRef,
  ReviewSkipReason,
} from "../../../shared/review-run";
import type { Event } from "../../core/types";
import { parseUnifiedDiff } from "./diff";
import { classifyPathSkip, isFileTooLarge, listProjectFiles, MAX_REVIEW_FILES } from "./filters";
import { git, gitLine } from "./git";
import { selectPaths } from "./match";
import type { ReviewScope, ScopeFile } from "./scope";
import { splitLines } from "./text";

export interface ReviewSessionLogSource {
  list(options?: {
    limit?: number;
  }): Promise<Array<{ id: string; title: string; updatedAt: string }>>;
  read(id: string): Promise<Event[]>;
}

async function detectDefaultBranch(cwd: string, signal?: AbortSignal): Promise<string | undefined> {
  const sym = await gitLine(cwd, ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"], signal);
  if (sym) return sym;
  for (const candidate of ["origin/main", "origin/master", "main", "master"]) {
    const ok = await gitLine(cwd, ["rev-parse", "--verify", "--quiet", candidate], signal);
    if (ok) return candidate;
  }
  return undefined;
}

async function readRulesFromBase(
  cwd: string,
  base: string | undefined,
  signal?: AbortSignal,
): Promise<string> {
  if (base) {
    const res = await git(cwd, ["show", `${base}:REVIEW.md`], { signal, maxBytes: 128 * 1024 });
    if (res.ok && res.stdout.trim().length > 0) return res.stdout;
  }
  try {
    return await readFile(join(cwd, "REVIEW.md"), "utf8");
  } catch {
    return "";
  }
}

async function listUntracked(cwd: string, signal?: AbortSignal): Promise<string[]> {
  const res = await git(cwd, ["ls-files", "--others", "--exclude-standard", "-z"], { signal });
  if (!res.ok) return [];
  return res.stdout.split("\0").filter((item) => item.length > 0);
}

function sessionChangedFiles(events: readonly Event[]): { files: string[]; intent: string } {
  const files = new Set<string>();
  let intent = "";
  for (const event of events) {
    if (event.type === "session.started" && !intent) intent = event.prompt;
    if (event.type === "tool.finished" && event.result.ok) {
      const data = event.result.data as { path?: unknown; edited?: unknown } | undefined;
      if (typeof data?.path === "string") files.add(data.path);
      if (Array.isArray(data?.edited)) {
        for (const item of data.edited) {
          if (typeof item === "string") files.add(item);
        }
      }
    }
  }
  return { files: [...files], intent };
}

async function buildChangeScope(
  cwd: string,
  diffArgs: readonly string[],
  base: string | undefined,
  head: string | undefined,
  detail: string | undefined,
  includeUntracked: boolean,
  intent: string,
  signal?: AbortSignal,
): Promise<ReviewScope> {
  const diffRes = await git(cwd, ["diff", "--unified=3", ...diffArgs], { signal });
  const parsed = parseUnifiedDiff(diffRes.stdout);
  const files: ScopeFile[] = [];
  const deleted: ScopeFile[] = [];
  const skipped: Array<{ path: string; reason: ReviewSkipReason }> = [];
  const notes: ReviewNote[] = [];
  if (diffRes.truncated) notes.push({ code: "diff-truncated" });

  const seen = new Set<string>();
  for (const entry of parsed) {
    seen.add(entry.path);
    if (entry.status === "deleted") {
      deleted.push({
        path: entry.path,
        status: "deleted",
        additions: entry.additions,
        deletions: entry.deletions,
        patch: entry.patch,
      });
      continue;
    }
    const skip = entry.binary ? "binary" : classifyPathSkip(entry.path);
    if (skip) {
      skipped.push({ path: entry.path, reason: skip });
      continue;
    }
    const sizeIssue = await isFileTooLarge(join(cwd, entry.path));
    if (sizeIssue) {
      skipped.push({ path: entry.path, reason: sizeIssue });
      continue;
    }
    files.push({
      path: entry.path,
      ...(entry.oldPath ? { oldPath: entry.oldPath } : {}),
      status: entry.status,
      additions: entry.additions,
      deletions: entry.deletions,
      changed: entry.changed,
      patch: entry.patch,
    });
  }

  if (includeUntracked) {
    for (const rel of await listUntracked(cwd, signal)) {
      if (seen.has(rel)) continue;
      const skip = classifyPathSkip(rel);
      if (skip) {
        skipped.push({ path: rel, reason: skip });
        continue;
      }
      const sizeIssue = await isFileTooLarge(join(cwd, rel));
      if (sizeIssue) {
        skipped.push({ path: rel, reason: sizeIssue });
        continue;
      }
      let additions = 0;
      try {
        additions = splitLines(await readFile(join(cwd, rel), "utf8")).length;
      } catch {
        skipped.push({ path: rel, reason: "missing" });
        continue;
      }
      files.push({ path: rel, status: "added", additions, deletions: 0 });
    }
  }

  files.sort((a, b) => a.path.localeCompare(b.path));
  if (files.length > MAX_REVIEW_FILES) {
    notes.push({ code: "files-capped", detail: `${files.length} -> ${MAX_REVIEW_FILES}` });
    files.length = MAX_REVIEW_FILES;
  }
  const rules = await readRulesFromBase(cwd, base, signal);
  if (rules.trim().length > 0) notes.push({ code: "rules" });
  return {
    kind: "change",
    ...(base ? { base } : {}),
    ...(head ? { head } : {}),
    ...(detail ? { detail } : {}),
    files,
    deleted,
    skipped,
    intent,
    rules,
    notes,
  };
}

async function resolvePresetSpec(
  cwd: string,
  kind: ReviewPresetKind,
  signal?: AbortSignal,
): Promise<{
  issue?: ReviewPreset["issue"];
  diffArgs?: string[];
  base?: string;
  head?: string;
  detail?: string;
  includeUntracked?: boolean;
  commits?: number;
}> {
  const isGit = await gitLine(cwd, ["rev-parse", "--is-inside-work-tree"], signal);
  if (isGit !== "true") return { issue: "no-git" };
  const head = await gitLine(cwd, ["rev-parse", "--short", "HEAD"], signal);
  if (!head) return { issue: "no-commits" };
  if (kind === "uncommitted") {
    return { diffArgs: ["HEAD"], base: head, includeUntracked: true };
  }
  if (kind === "last-commit") {
    const parent = await gitLine(cwd, ["rev-parse", "--short", "HEAD~1"], signal);
    const subject = await gitLine(cwd, ["log", "-1", "--pretty=%s"], signal);
    if (!parent) return { issue: "no-commits" };
    return {
      diffArgs: [`${parent}..HEAD`],
      base: parent,
      head,
      ...(subject ? { detail: subject } : {}),
      commits: 1,
    };
  }
  if (kind === "unpushed") {
    const upstream = await gitLine(
      cwd,
      ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
      signal,
    );
    if (!upstream) return { issue: "no-upstream" };
    const count = Number(
      (await gitLine(cwd, ["rev-list", "--count", `${upstream}..HEAD`], signal)) ?? "0",
    );
    return {
      diffArgs: [`${upstream}..HEAD`],
      base: upstream,
      head,
      detail: upstream,
      commits: count,
    };
  }
  if (kind === "branch") {
    const def = await detectDefaultBranch(cwd, signal);
    if (!def) return { issue: "no-default-branch" };
    const current = await gitLine(cwd, ["branch", "--show-current"], signal);
    if (current && (def === current || def.endsWith(`/${current}`))) {
      return { issue: "on-default-branch", detail: def };
    }
    const mergeBase = await gitLine(cwd, ["merge-base", def, "HEAD"], signal);
    if (!mergeBase) return { issue: "no-default-branch" };
    const shortBase = mergeBase.slice(0, 8);
    const count = Number(
      (await gitLine(cwd, ["rev-list", "--count", `${mergeBase}..HEAD`], signal)) ?? "0",
    );
    return {
      diffArgs: [mergeBase],
      base: shortBase,
      detail: def,
      includeUntracked: true,
      commits: count,
    };
  }
  const tag = await gitLine(cwd, ["describe", "--tags", "--abbrev=0"], signal);
  if (!tag) return { issue: "no-release-tag" };
  const count = Number(
    (await gitLine(cwd, ["rev-list", "--count", `${tag}..HEAD`], signal)) ?? "0",
  );
  return { diffArgs: [tag], base: tag, detail: tag, includeUntracked: true, commits: count };
}

export async function resolveReviewScope(
  cwd: string,
  target: ReviewTarget,
  sessions: ReviewSessionLogSource,
  signal?: AbortSignal,
): Promise<ReviewScope> {
  if (
    target.kind === "uncommitted" ||
    target.kind === "last-commit" ||
    target.kind === "unpushed" ||
    target.kind === "branch" ||
    target.kind === "since-release"
  ) {
    const spec = await resolvePresetSpec(cwd, target.kind, signal);
    if (spec.issue || !spec.diffArgs) {
      throw new Error(`Review target "${target.kind}" is unavailable: ${spec.issue ?? "empty"}.`);
    }
    const logRange = spec.head && spec.base ? `${spec.base}..${spec.head}` : undefined;
    const intent = logRange
      ? (await git(cwd, ["log", "--pretty=%s", "-n", "20", logRange], { signal })).stdout.trim()
      : "";
    return buildChangeScope(
      cwd,
      spec.diffArgs,
      spec.base,
      spec.head,
      spec.detail,
      spec.includeUntracked === true,
      intent,
      signal,
    );
  }
  if (target.kind === "range") {
    const diffArgs = target.to ? [`${target.from}..${target.to}`] : [target.from];
    const intent = (
      await git(cwd, ["log", "--pretty=%s", "-n", "20", ...diffArgs], { signal })
    ).stdout.trim();
    return buildChangeScope(
      cwd,
      diffArgs,
      target.from,
      target.to,
      target.to ? `${target.from}..${target.to}` : target.from,
      false,
      intent,
      signal,
    );
  }
  const all = await listProjectFiles(cwd);
  let chosen = all;
  let intent = "";
  if (target.kind === "paths") {
    chosen = selectPaths(target.paths, all);
  } else if (target.kind === "session") {
    const events = await sessions.read(target.sessionId).catch(() => []);
    const fact = sessionChangedFiles(events);
    intent = fact.intent;
    chosen = fact.files.filter((rel) => existsSync(join(cwd, rel)));
  }
  const files: ScopeFile[] = [];
  const skipped: Array<{ path: string; reason: ReviewSkipReason }> = [];
  const notes: ReviewNote[] = [];
  for (const rel of chosen) {
    const skip = classifyPathSkip(rel);
    if (skip) {
      skipped.push({ path: rel, reason: skip });
      continue;
    }
    const sizeIssue = await isFileTooLarge(join(cwd, rel));
    if (sizeIssue) {
      skipped.push({ path: rel, reason: sizeIssue });
      continue;
    }
    files.push({ path: rel, status: "present", additions: 0, deletions: 0 });
  }
  if (files.length > MAX_REVIEW_FILES) {
    notes.push({ code: "files-capped", detail: `${files.length} -> ${MAX_REVIEW_FILES}` });
    files.length = MAX_REVIEW_FILES;
  }
  const rules = await readRulesFromBase(cwd, undefined, signal);
  if (rules.trim().length > 0) notes.push({ code: "rules" });
  return { kind: "area", files, deleted: [], skipped, intent, rules, notes };
}

export async function buildReviewOverview(
  cwd: string,
  sessions: ReviewSessionLogSource,
  activeRunId?: string,
  signal?: AbortSignal,
): Promise<ReviewOverview> {
  const isGit = (await gitLine(cwd, ["rev-parse", "--is-inside-work-tree"], signal)) === "true";
  const branch = isGit ? await gitLine(cwd, ["branch", "--show-current"], signal) : undefined;
  const presetKinds: ReviewPresetKind[] = [
    "uncommitted",
    "last-commit",
    "unpushed",
    "branch",
    "since-release",
  ];
  const presets: ReviewPreset[] = await Promise.all(
    presetKinds.map(async (kind) => {
      if (!isGit) return { kind, issue: "no-git" as const, files: 0, additions: 0, deletions: 0 };
      const spec = await resolvePresetSpec(cwd, kind, signal);
      if (spec.issue || !spec.diffArgs) {
        return {
          kind,
          issue: spec.issue ?? ("empty" as const),
          files: 0,
          additions: 0,
          deletions: 0,
          ...(spec.detail ? { detail: spec.detail } : {}),
        };
      }
      const scope = await buildChangeScope(
        cwd,
        spec.diffArgs,
        spec.base,
        spec.head,
        spec.detail,
        spec.includeUntracked === true,
        "",
        signal,
      );
      const additions = scope.files.reduce((sum, f) => sum + f.additions, 0);
      const deletions =
        scope.files.reduce((sum, f) => sum + f.deletions, 0) +
        scope.deleted.reduce((sum, f) => sum + f.deletions, 0);
      const totalFiles = scope.files.length + scope.deleted.length;
      return {
        kind,
        ...(totalFiles === 0 ? { issue: "empty" as const } : {}),
        files: totalFiles,
        additions,
        deletions,
        ...(spec.commits === undefined ? {} : { commits: spec.commits }),
        ...(spec.detail ? { detail: spec.detail } : {}),
      };
    }),
  );
  const recentLogs = await sessions.list({ limit: 8 }).catch(() => []);
  const sessionRefs: ReviewSessionRef[] = [];
  for (const item of recentLogs) {
    const events = await sessions.read(item.id).catch(() => []);
    const fact = sessionChangedFiles(events);
    const existing = fact.files.filter((rel) => existsSync(join(cwd, rel))).length;
    if (existing > 0) {
      sessionRefs.push({
        id: item.id,
        title: item.title,
        updatedAt: item.updatedAt,
        files: existing,
      });
    }
  }
  const projectFiles = (await listProjectFiles(cwd, 2000)).length;
  return {
    git: isGit,
    ...(branch ? { branch } : {}),
    presets,
    sessions: sessionRefs,
    projectFiles,
    rules: existsSync(join(cwd, "REVIEW.md")),
    ...(activeRunId ? { activeRunId } : {}),
  };
}
