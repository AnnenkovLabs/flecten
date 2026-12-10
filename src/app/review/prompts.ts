import { readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { BuiltinLensId, ReviewLens } from "../../../shared/review";
import type { ReviewFinding } from "../../../shared/review-run";
import type { ReviewerPlan } from "./plan";
import { fence } from "./text";

const PROMPTS_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "../../../prompts/review");

async function readPrompt(rel: string): Promise<string> {
  return (await readFile(join(PROMPTS_DIR, rel), "utf8")).trim();
}

export async function loadLensSection(lens: ReviewLens): Promise<string> {
  if (lens.kind === "custom") {
    return `# Lens: ${lens.title}\n\n${lens.instructions.trim()}`;
  }
  return readPrompt(`lenses/${lens.id as BuiltinLensId}.md`);
}

export async function buildReviewerSystemPrompt(
  plan: ReviewerPlan,
  rules: string,
  dismissals: readonly string[],
  note?: string,
  language?: string,
): Promise<string> {
  const [base, modeText, ...lensTexts] = await Promise.all([
    readPrompt("reviewer.md"),
    readPrompt(plan.stance === "single" ? "mode-single.md" : "mode-panel.md"),
    ...plan.lenses.map((lens) => loadLensSection(lens)),
  ]);
  const parts = [base, modeText, `## Lenses\n\n${lensTexts.join("\n\n")}`];
  if (rules.trim().length > 0) {
    parts.push(
      `## Project review rules (from base REVIEW.md)\n\n${fence(rules.trim(), "markdown")}`,
    );
  }
  if (dismissals.length > 0) {
    parts.push(
      `## Remembered intended decisions (do not raise again)\n\n${dismissals.map((d) => `- ${d}`).join("\n")}`,
    );
  }
  if (note && note.trim().length > 0) {
    parts.push(`## User note\n\n${note.trim()}`);
  }
  if (language && language.trim().length > 0) {
    parts.push(`Write titles, bodies, suggestions and notes in language: ${language.trim()}.`);
  }
  return parts.join("\n\n");
}

export async function buildVerifierSystemPrompt(rules: string, language?: string): Promise<string> {
  const parts = [await readPrompt("verifier.md")];
  if (rules.trim().length > 0) {
    parts.push(`## Project review rules\n\n${fence(rules.trim(), "markdown")}`);
  }
  if (language && language.trim().length > 0) {
    parts.push(`Write reasons in language: ${language.trim()}.`);
  }
  return parts.join("\n\n");
}

export async function buildJudgeSystemPrompt(language?: string): Promise<string> {
  const parts = [await readPrompt("judge.md")];
  if (language && language.trim().length > 0) {
    parts.push(`Write the closing summary in language: ${language.trim()}.`);
  }
  return parts.join("\n\n");
}

export async function buildSuggestSystemPrompt(language?: string): Promise<string> {
  const parts = [await readPrompt("suggest.md")];
  if (language && language.trim().length > 0) {
    parts.push(`Interface language: ${language.trim()}.`);
  }
  return parts.join("\n\n");
}

export async function buildFixHandoffPrompt(findings: readonly ReviewFinding[]): Promise<string> {
  const header = await readPrompt("fix-handoff.md");
  const items = findings.map((f, i) => {
    const lines = [
      `## Finding ${i + 1}: ${f.title}`,
      `- id: ${f.id}`,
      `- severity: ${f.severity}, confidence: ${f.confidence}`,
      `- location: ${f.file}:${f.startLine}-${f.endLine}`,
      `- details: ${f.body}`,
    ];
    if (f.evidence) lines.push("- evidence:", fence(f.evidence));
    if (f.suggestion) lines.push(`- suggestion: ${f.suggestion}`);
    return lines.join("\n");
  });
  return `${header}\n\n${items.join("\n\n")}`;
}
