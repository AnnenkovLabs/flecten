import skillsCatalogPrompt from "../../prompts/skills-catalog.md" with { type: "text" };
import { markdownValue } from "../util/markdown";
import { oneLine } from "../util/text";
import type { Skill, SkillSource, SkillTrust } from "./schema";

/** Descriptions share this space. Every installed skill keeps its name in the catalog. */
const DESCRIPTION_SPACE = 24_000;

export interface SkillCommand {
  name: string;
  description: string;
  source: SkillSource;
  trust: SkillTrust;
  allowedTools: string[];
  argumentHint?: string;
  version?: string;
}

export function listSkillCommands(skills: readonly Skill[]): SkillCommand[] {
  return skills.map((skill) => ({
    name: skill.name,
    description: skill.description,
    source: skill.source,
    trust: skill.trust,
    allowedTools: skill.allowedTools ?? [],
    ...(skill.argumentHint ? { argumentHint: skill.argumentHint } : {}),
    ...(skill.version ? { version: skill.version } : {}),
  }));
}

/**
 * The longest description that fits when all of them share the space: short descriptions stay
 * whole and only the longest ones give way, all to the same length.
 */
function descriptionLimit(descriptions: readonly string[], space: number): number {
  const lengths = descriptions.map((text) => text.length).sort((left, right) => left - right);
  let remaining = space;
  for (const [index, length] of lengths.entries()) {
    const share = Math.floor(remaining / (lengths.length - index));
    if (length > share) return share;
    remaining -= length;
  }
  return Number.POSITIVE_INFINITY;
}

/** Skills the user does not trust cannot be loaded, so they are not offered. */
export function renderSkillCatalog(skills: readonly Skill[]): string | undefined {
  const offered = skills.filter((skill) => skill.trust === "trusted");
  if (offered.length === 0) return undefined;
  const descriptions = offered.map((skill) => oneLine(skill.description));
  const limit = descriptionLimit(descriptions, DESCRIPTION_SPACE);
  const lines = offered.map((skill, index) => {
    const full = descriptions[index] ?? "";
    const description = full.length > limit ? `${full.slice(0, limit).trimEnd()}...` : full;
    const tools = skill.allowedTools?.length
      ? ` (limits tools to ${skill.allowedTools.map(markdownValue).join(", ")})`
      : "";
    return `- ${markdownValue(skill.name)}: ${description}${tools}`;
  });
  return ["# Available skills", "", skillsCatalogPrompt.trim(), "", ...lines].join("\n");
}
