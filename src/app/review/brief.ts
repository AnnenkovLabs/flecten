import type { ReviewRun } from "../../../shared/review-run";
import { addUsage, type ReviewRunnerDeps, runAgent } from "./agents";
import { classifyPathSkip, listProjectFiles } from "./filters";
import { cleanPattern } from "./match";
import { buildBriefSystemPrompt } from "./prompts";
import { BriefOutputSchema } from "./schemas";
import { structureSections } from "./suggest";

const MAX_PATTERNS = 40;
const MAX_PATTERN_LENGTH = 400;

/** What the scope finder reads: the user's words first, then the map of the project. */
function briefPrompt(text: string, files: readonly string[]): string {
  const description = `## Description from the user\n\n${text.trim()}`;
  return [description, ...structureSections(files)].join("\n\n");
}

/**
 * Asks a read-only agent which paths hold the scope the user described in words. The run pays
 * for the agent. The caller matches the returned patterns against real files.
 */
export async function findBriefPaths(
  deps: ReviewRunnerDeps,
  run: ReviewRun,
  text: string,
  signal: AbortSignal,
): Promise<string[]> {
  const files = (await listProjectFiles(deps.cwd)).filter(
    (path) => classifyPathSkip(path) === undefined,
  );
  const config = deps.config();
  const report = await runAgent(deps, {
    role: "suggest",
    id: "brief",
    model: run.models[0] ?? { provider: config.provider, model: config.model },
    system: buildBriefSystemPrompt(),
    prompt: briefPrompt(text, files),
    schema: BriefOutputSchema,
    signal,
  });
  addUsage(run, report.usage);
  if (!report.ok) throw new Error(report.error);
  return report.data.paths
    .map(cleanPattern)
    .filter((path) => path.length > 0 && path.length <= MAX_PATTERN_LENGTH)
    .slice(0, MAX_PATTERNS);
}
