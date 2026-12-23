import cardPrompt from "../../prompts/skill-card.md" with { type: "text" };
import { type SkillCard, SkillCardSchema } from "../../shared/skills";
import type { StructuredOutputFormat } from "../config/schema";
import type { Usage } from "../core/types";
import { markdownCode, markdownValue } from "../util/markdown";
import { oneLine } from "../util/text";
import { askForJson, type SkillModel } from "./inference";
import { loadSkill } from "./load";
import type { Skill } from "./schema";

const texts = { type: "array", items: { type: "string" } };
const CARD_FORMAT: StructuredOutputFormat = {
  name: "skill_card",
  strict: true,
  schema: {
    type: "object",
    properties: {
      situations: texts,
      changes: { type: "string" },
      notFor: texts,
      closest: {
        type: "array",
        items: {
          type: "object",
          properties: { skill: { type: "string" }, difference: { type: "string" } },
          required: ["skill", "difference"],
          additionalProperties: false,
        },
      },
      when: { type: "string" },
    },
    required: ["situations", "changes", "notFor", "closest", "when"],
    additionalProperties: false,
  },
};

const WrittenCardSchema = SkillCardSchema.required({ when: true });

/** Describe one skill against all the others, which are the same cached prefix for every card. */
export async function writeSkillCard(
  target: SkillModel,
  skill: Skill,
  installed: readonly Skill[],
  onUsage: (usage: Usage) => void,
  signal: AbortSignal,
  onStart: () => void,
): Promise<SkillCard> {
  const loaded = await loadSkill(skill);
  if (!loaded.ok) throw new Error(loaded.error);
  const card = await askForJson(
    target,
    {
      system: [
        cardPrompt.trim(),
        "## Installed skills",
        installed
          .map((entry) => `- ${markdownValue(entry.name)}: ${oneLine(entry.description)}`)
          .join("\n"),
      ].join("\n\n"),
      data: [
        "# Skill to describe",
        `Name: ${markdownValue(skill.name)}`,
        `Description: ${oneLine(skill.description)}`,
        "## Skill text",
        markdownCode(loaded.body, "markdown"),
      ].join("\n\n"),
      cacheKey: "flecten:skill-cards",
      format: CARD_FORMAT,
      schema: WrittenCardSchema,
      onUsage,
      onStart,
    },
    signal,
  );
  const others = new Set(
    installed.map((entry) => entry.name).filter((name) => name !== skill.name),
  );
  return { ...card, closest: card.closest.filter((entry) => others.has(entry.skill)) };
}
