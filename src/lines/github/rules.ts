import heading from "../../../prompts/lines/github/code-rules.md" with { type: "text" };
import engineering from "../../../prompts/lines/github/dopamine-engineering.md" with {
  type: "text",
};
import standards from "../../../prompts/lines/github-standards.md" with { type: "text" };
import type { LinesLine } from "../../../shared/lines";
import { splitPage } from "../../atlas/frontmatter";

/** A line with GitHub connected, or made from the GitHub template. */
export const isGitHubLine = (line: LinesLine) => line.github || line.template === "github";

/** Constant text, so the prompt cache holds. */
export const githubStandards = standards.trim();
const [before = "", after = ""] = heading.trim().split("{{rules}}");
export const codeRules = before + splitPage(engineering).body.trim() + after;

/** What a GitHub line has after its system prompt. */
export const linePrompt = (line: LinesLine) =>
  isGitHubLine(line) ? [githubStandards, codeRules] : [];
/** Every coding task a GitHub line delegates carries the same rules in its brief. */
export const withCodeRules = (line: LinesLine, brief: string) =>
  isGitHubLine(line) ? `${brief}\n\n${codeRules}` : brief;
