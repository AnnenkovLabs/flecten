import skillsCatalogPrompt from "../../prompts/skills-catalog.md" with { type: "text" };
import shortenedPrompt from "../../prompts/skills-catalog-shortened.md" with { type: "text" };
import { markdownValue } from "../util/markdown";
import { oneLine, sharedLimit } from "../util/text";
import type { Skill, SkillSource, SkillTrust } from "./schema";

/** Descriptions share this space. Every installed skill keeps its name in the catalog. */
const DESCRIPTION_SPACE = 24_000;
/** A shorter rest of a description says nothing, so the name stands alone. */
const MIN_DESCRIPTION = 24;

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
 * Skills the user does not trust cannot be loaded, so they are not offered. Every other one is
 * named, whatever the space, with the moment to open it, or its author's description until that
 * line is written; `space` is what these texts share.
 */
export function renderSkillCatalog(
  skills: readonly Skill[],
  moments: ReadonlyMap<string, string> = new Map(),
  space = DESCRIPTION_SPACE,
): string | undefined {
  const offered = skills.filter((skill) => skill.trust === "trusted");
  if (offered.length === 0) return undefined;
  const descriptions = offered.map((skill) =>
    oneLine(moments.get(skill.name) ?? skill.description),
  );
  const limit = sharedLimit(
    descriptions.map((text) => text.length),
    space,
  );
  const lines = offered.map((skill, index) => {
    const full = descriptions[index] ?? "";
    const short = limit < MIN_DESCRIPTION ? "" : `${full.slice(0, limit).trimEnd()}...`;
    const description = full.length > limit ? short : full;
    const tools = skill.allowedTools?.length
      ? ` (limits tools to ${skill.allowedTools.map(markdownValue).join(", ")})`
      : "";
    return `- ${markdownValue(skill.name)}${description ? `: ${description}` : ""}${tools}`;
  });
  const note = Number.isFinite(limit) ? ["", shortenedPrompt.trim()] : [];
  return ["# Available skills", "", skillsCatalogPrompt.trim(), ...note, "", ...lines].join("\n");
}

/** The catalog within `chars`, down to the bare names of all skills. */
export function fitSkillCatalog(
  skills: readonly Skill[],
  moments: ReadonlyMap<string, string> | undefined,
  chars: number,
): string {
  const names = renderSkillCatalog(skills, moments, 0) ?? "";
  // Each shortened description also takes its colon and ellipsis.
  const space = chars - names.length - skills.length * 5;
  return renderSkillCatalog(skills, moments, Math.min(DESCRIPTION_SPACE, Math.max(0, space))) ?? "";
}
