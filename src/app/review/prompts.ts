import brief from "../../../prompts/review/brief.md" with { type: "text" };
import fixHandoff from "../../../prompts/review/fix-handoff.md" with { type: "text" };
import judge from "../../../prompts/review/judge.md" with { type: "text" };
import accessibility from "../../../prompts/review/lenses/accessibility.md" with { type: "text" };
import adversarial from "../../../prompts/review/lenses/adversarial.md" with { type: "text" };
import contracts from "../../../prompts/review/lenses/contracts.md" with { type: "text" };
import correctness from "../../../prompts/review/lenses/correctness.md" with { type: "text" };
import intent from "../../../prompts/review/lenses/intent.md" with { type: "text" };
import maintain from "../../../prompts/review/lenses/maintainability.md" with { type: "text" };
import performance from "../../../prompts/review/lenses/performance.md" with { type: "text" };
import security from "../../../prompts/review/lenses/security.md" with { type: "text" };
import seo from "../../../prompts/review/lenses/seo.md" with { type: "text" };
import tests from "../../../prompts/review/lenses/tests.md" with { type: "text" };
import modePanel from "../../../prompts/review/mode-panel.md" with { type: "text" };
import modeSingle from "../../../prompts/review/mode-single.md" with { type: "text" };
import reviewer from "../../../prompts/review/reviewer.md" with { type: "text" };
import suggest from "../../../prompts/review/suggest.md" with { type: "text" };
import verifier from "../../../prompts/review/verifier.md" with { type: "text" };
import type { BuiltinLensId, ReviewLens } from "../../../shared/review";
import type { ReviewFinding } from "../../../shared/review-run";
import type { ReviewerPlan } from "./plan";
import { fence } from "./text";

// Prompts are imported as text, so the compiled agent carries them and reads nothing from disk.
const LENSES: Record<BuiltinLensId, string> = {
  correctness,
  security,
  performance,
  maintainability: maintain,
  tests,
  intent,
  adversarial,
  accessibility,
  seo,
  contracts,
};

const LANGUAGES: Record<string, string> = {
  en: "English",
  ru: "Russian",
  uk: "Ukrainian",
  es: "Spanish",
  "pt-BR": "Brazilian Portuguese",
  ja: "Japanese",
  "zh-Hans": "Simplified Chinese",
};

const KEEP_CODE = "Keep code, paths and quotes as they are.";

/** What a reviewer is told besides its role, its mode and its lenses. */
export interface ReviewerBrief {
  rules: string;
  /** Findings the user marked as intended earlier: `file: title`. */
  decisions: readonly string[];
  note?: string | undefined;
  language?: string | undefined;
  maxTurns: number;
}

function languageName(language: string | undefined): string | undefined {
  const code = language?.trim();
  if (!code) return undefined;
  return LANGUAGES[code] ?? code;
}

function rulesSection(rules: string): string | undefined {
  const text = rules.trim();
  if (text.length === 0) return undefined;
  return `## Project review rules\n\n${fence(text, "markdown")}`;
}

export function loadLensSection(lens: ReviewLens): string {
  if (lens.kind === "custom") return `# Lens: ${lens.title}\n\n${lens.instructions.trim()}`;
  return LENSES[lens.id].trim();
}

export function buildReviewerSystemPrompt(plan: ReviewerPlan, brief: ReviewerBrief): string {
  const parts = [
    reviewer.trim(),
    (plan.stance === "single" ? modeSingle : modePanel).trim(),
    `## Lenses\n\n${plan.lenses.map(loadLensSection).join("\n\n")}`,
  ];
  const rules = rulesSection(brief.rules);
  if (rules) parts.push(rules);
  if (brief.decisions.length > 0) {
    parts.push(
      [
        "## Known decisions",
        "",
        "The user marked these as intended. Do not raise them again.",
        "",
        ...brief.decisions.map((item) => `- ${item}`),
      ].join("\n"),
    );
  }
  const note = brief.note?.trim();
  if (note) parts.push(`## User note\n\n${note}`);
  parts.push(
    [
      "## Budget",
      "",
      `You have at most ${brief.maxTurns} turns. One turn may hold several tool calls: batch them.`,
      "Keep the last turn for the JSON result. A run that ends without it is lost.",
    ].join("\n"),
  );
  const language = languageName(brief.language);
  if (language) {
    parts.push(`Write titles, bodies, suggestions and notes in ${language}. ${KEEP_CODE}`);
  }
  return parts.join("\n\n");
}

export function buildVerifierSystemPrompt(rules: string, language?: string): string {
  const parts = [verifier.trim()];
  const section = rulesSection(rules);
  if (section) parts.push(section);
  const name = languageName(language);
  if (name) parts.push(`Write reasons in ${name}. ${KEEP_CODE}`);
  return parts.join("\n\n");
}

export function buildJudgeSystemPrompt(language?: string): string {
  const name = languageName(language);
  return name ? `${judge.trim()}\n\nWrite the summary in ${name}.` : judge.trim();
}

export function buildSuggestSystemPrompt(language?: string): string {
  const name = languageName(language);
  return name ? `${suggest.trim()}\n\nInterface language: ${name}.` : suggest.trim();
}

/** The scope finder returns paths only, so it needs no interface language. */
export function buildBriefSystemPrompt(): string {
  return brief.trim();
}

/** The first message of the chat that fixes findings: the instructions and the findings. */
export function buildFixHandoffPrompt(findings: readonly ReviewFinding[]): string {
  const items = findings.map((finding, index) => {
    const lines = [
      `## Finding ${index + 1}: ${finding.title}`,
      "",
      `- id: ${finding.id}`,
      `- severity: ${finding.severity}, confidence: ${finding.confidence}`,
      `- location: ${finding.file}:${finding.startLine}-${finding.endLine}`,
      `- claim: ${finding.body}`,
    ];
    if (finding.suggestion) lines.push(`- suggested fix: ${finding.suggestion}`);
    if (finding.evidence) lines.push("- quoted code:", fence(finding.evidence));
    return lines.join("\n");
  });
  return `${fixHandoff.trim()}\n\n${items.join("\n\n")}`;
}
