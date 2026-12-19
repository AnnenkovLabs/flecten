import deliveryPrompt from "../../prompts/skill-delivery.md" with { type: "text" };
import type { SkillReference } from "../../shared/skills";
import { estimateTokens, PROFILE_4 } from "../context";
import { markdownValue } from "../util/markdown";
import type { LoadedSkill } from "./load";
import type { SkillPick } from "./scout";

interface ReadySkill {
  pick: SkillPick;
  loaded: LoadedSkill & { ok: true };
}

function section({ pick, loaded }: ReadySkill): string {
  const { skill, body, resources } = loaded;
  return [
    `## ${markdownValue(skill.name)}`,
    "",
    `- Why it is here: ${pick.reason}`,
    `- Directory for relative paths: ${markdownValue(skill.directory)}`,
    ...(resources.length > 0
      ? [
          `- More files, read with \`skill({ name: ${JSON.stringify(skill.name)}, resource: "<path>" })\`: ${resources.map(markdownValue).join(", ")}`,
        ]
      : []),
    "",
    body,
  ].join("\n");
}

/** Author text goes in verbatim or not at all; a skill that does not fit is only named. */
export function renderSkillDelivery(ready: readonly ReadySkill[], maxTokens: number) {
  const included: ReadySkill[] = [];
  const tooLarge: ReadySkill[] = [];
  const sections: string[] = [];
  let used = 0;
  for (const entry of ready) {
    const text = section(entry);
    const tokens = estimateTokens(text, PROFILE_4).tokens;
    if (used + tokens > maxTokens) {
      tooLarge.push(entry);
      continue;
    }
    used += tokens;
    included.push(entry);
    sections.push(text);
  }
  if (tooLarge.length > 0)
    sections.push(
      [
        "## Matching skills that are not loaded",
        "",
        "These also match, but are too long to add here. Load one with `skill({ name })` before the part of the work it covers.",
        "",
        ...tooLarge.map(({ pick }) => `- ${markdownValue(pick.name)}: ${pick.reason}`),
      ].join("\n"),
    );
  return {
    text: sections.length > 0 ? [deliveryPrompt.trim(), ...sections].join("\n\n") : undefined,
    included,
    tooLarge,
  };
}

export function deliveryReference(loaded: LoadedSkill & { ok: true }): SkillReference {
  const { skill, resources, revision } = loaded;
  return {
    name: skill.name,
    revision,
    directory: skill.directory,
    resources,
    trust: skill.trust,
    ...(skill.version ? { version: skill.version } : {}),
  };
}
