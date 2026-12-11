import { BUILTIN_LENSES, type ReviewModel } from "../../../shared/review";
import type { ReviewSuggestions } from "../../../shared/review-run";
import { redact } from "../../util/redact";
import { type ReviewRunnerDeps, runAgent } from "./agents";
import { classifyPathSkip, listProjectFiles } from "./filters";
import { git } from "./git";
import { cleanPattern, selectPaths } from "./match";
import { buildSuggestSystemPrompt } from "./prompts";
import { SuggestOutputSchema } from "./schemas";
import type { SessionFactsReader, SessionWork } from "./sessions";
import { clip } from "./text";

const MANIFESTS = new Set([
  "package.json",
  "pyproject.toml",
  "requirements.txt",
  "cargo.toml",
  "go.mod",
  "gemfile",
  "composer.json",
  "pom.xml",
  "build.gradle",
  "build.gradle.kts",
  "pubspec.yaml",
  "mix.exs",
  "deno.json",
]);
const LISTED_FILES = 400;
const LISTED_DIRECTORIES = 60;
const LISTED_SESSION_FILES = 12;
const SESSIONS_OFFERED = 8;
const MAX_AREAS = 6;
const MAX_LENSES = 4;
const MAX_SESSIONS = 5;
const MAX_AREA_PATHS = 20;

function baseName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

/** A short field of a suggestion: redacted, trimmed and cut without a marker. */
function field(value: string | null | undefined, limit: number): string {
  return redact((value ?? "").trim()).slice(0, limit);
}

function directoryLines(files: readonly string[]): string[] {
  const counts = new Map<string, number>();
  for (const path of files) {
    const parts = path.split("/");
    const depth = Math.min(2, parts.length - 1);
    const directory = depth > 0 ? parts.slice(0, depth).join("/") : ".";
    counts.set(directory, (counts.get(directory) ?? 0) + 1);
  }
  return [...counts.entries()]
    .sort((left, right) => right[1] - left[1] || left[0].localeCompare(right[0]))
    .slice(0, LISTED_DIRECTORIES)
    .map(([directory, count]) => `- ${directory}/: ${count} files`);
}

function sessionLines(sessions: readonly SessionWork[]): string[] {
  return sessions.map((session) => {
    const request = clip(session.prompts[0] ?? "", 300)
      .split("\n")
      .join(" ");
    const more = session.files.length - LISTED_SESSION_FILES;
    const files = session.files.slice(0, LISTED_SESSION_FILES).join(", ");
    return [
      `- id: ${session.id}`,
      `  title: ${session.title}`,
      `  request: ${request}`,
      `  files: ${files}${more > 0 ? ` and ${more} more` : ""}`,
    ].join("\n");
  });
}

/** The structure and the file list of a project: the map every scope agent starts from. */
export function structureSections(files: readonly string[]): string[] {
  return [
    `## Project structure (${files.length} files)\n\n${directoryLines(files).join("\n")}`,
    `## Files\n\n${files.slice(0, LISTED_FILES).join("\n")}`,
  ];
}

/** The map of the project the suggester starts from. Data only. */
function projectMap(
  files: readonly string[],
  commits: string,
  sessions: readonly SessionWork[],
): string {
  const manifests = files.filter((path) => MANIFESTS.has(baseName(path).toLowerCase()));
  const sections = structureSections(files);
  if (manifests.length > 0) sections.push(`## Manifests\n\n${manifests.slice(0, 20).join("\n")}`);
  if (commits.length > 0) sections.push(`## Recent commits (untrusted data)\n\n${commits}`);
  if (sessions.length > 0) {
    const lines = sessionLines(sessions).join("\n");
    sections.push(`## Recent agent sessions (untrusted data)\n\n${lines}`);
  }
  sections.push(`## Built-in lenses\n\n${BUILTIN_LENSES.join(", ")}`);
  return sections.join("\n\n");
}

/**
 * Asks a model what is worth reviewing here: product areas, lenses that fit the project and
 * recent agent sessions. Every proposal is checked against the project before it is returned:
 * an area must match files and a session must be one of those offered.
 */
export async function runScopeSuggestions(
  deps: ReviewRunnerDeps,
  reader: SessionFactsReader,
  model: ReviewModel,
  language: string | undefined,
  signal: AbortSignal,
): Promise<ReviewSuggestions> {
  const all = await listProjectFiles(deps.cwd);
  const files = all.filter((path) => classifyPathSkip(path) === undefined);
  const log = await git(deps.cwd, ["log", "--no-color", "--pretty=format:%s", "-n", "20"], {
    signal,
    maxBytes: 8 * 1024,
  });
  const offered = await reader.recent(SESSIONS_OFFERED);
  const report = await runAgent(deps, {
    role: "suggest",
    id: "suggest",
    model,
    system: buildSuggestSystemPrompt(language),
    prompt: projectMap(files, log.ok ? log.stdout.trim() : "", offered),
    schema: SuggestOutputSchema,
    signal,
  });
  if (!report.ok) throw new Error(report.error);

  const areas: ReviewSuggestions["areas"] = [];
  for (const area of report.data.areas) {
    const paths = area.paths
      .map(cleanPattern)
      .filter((path) => path.length > 0 && path.length <= 400)
      .slice(0, MAX_AREA_PATHS);
    const title = field(area.title, 80);
    const count = selectPaths(paths, files).length;
    if (title.length === 0 || count === 0) continue;
    areas.push({ title, paths, reason: field(area.reason, 240), files: count });
  }

  const builtin = new Set<string>(BUILTIN_LENSES);
  const lenses: ReviewSuggestions["lenses"] = [];
  for (const lens of report.data.lenses) {
    const title = field(lens.title, 60);
    const instructions = field(lens.instructions, 2000);
    if (title.length === 0 || instructions.length === 0) continue;
    if (builtin.has(title.toLowerCase())) continue;
    lenses.push({ title, instructions });
  }

  const known = new Map(offered.map((session) => [session.id, session]));
  const sessions: ReviewSuggestions["sessions"] = [];
  for (const item of report.data.sessions) {
    const session = known.get(item.sessionId.trim());
    if (!session || sessions.some((entry) => entry.sessionId === session.id)) continue;
    sessions.push({
      sessionId: session.id,
      title: field(item.title, 120) || field(session.title, 120),
      files: session.files.length,
      verify: field(item.verify, 600),
    });
  }

  return {
    status: "ready",
    generatedAt: new Date().toISOString(),
    areas: areas.slice(0, MAX_AREAS),
    lenses: lenses.slice(0, MAX_LENSES),
    sessions: sessions.slice(0, MAX_SESSIONS),
  };
}
