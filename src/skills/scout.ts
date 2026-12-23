import { z } from "zod";
import scoutPrompt from "../../prompts/skill-scout.md" with { type: "text" };
import type { SkillCard } from "../../shared/skills";
import type { StructuredOutputFormat } from "../config/schema";
import type { Usage } from "../core/types";
import { markdownData, markdownValue } from "../util/markdown";
import { oneLine } from "../util/text";
import { askForJson, type SkillModel } from "./inference";
import type { Skill } from "./schema";

const ScoutAnswerSchema = z.object({
  candidates: z.array(z.object({ skill: z.string(), reason: z.string(), apply: z.boolean() })),
});

const SCOUT_FORMAT: StructuredOutputFormat = {
  name: "skill_selection",
  strict: true,
  schema: {
    type: "object",
    properties: {
      candidates: {
        type: "array",
        items: {
          type: "object",
          properties: {
            skill: { type: "string" },
            reason: { type: "string" },
            apply: { type: "boolean" },
          },
          required: ["skill", "reason", "apply"],
          additionalProperties: false,
        },
      },
    },
    required: ["candidates"],
    additionalProperties: false,
  },
};

export interface SkillPick {
  name: string;
  reason: string;
}

export interface ScoutSituation {
  /** Who receives the skills, so reply style and execution skills reach the right agent. */
  recipient: string;
  conversation: ReadonlyArray<{ role: "user" | "assistant"; text: string }>;
  active: readonly string[];
  /** What has just been asked: a user message, a correction, or a need stated by the agent. */
  next: { title: string; text: string };
}

function candidate(skill: Skill, card: SkillCard | undefined): string {
  return [
    `### ${markdownValue(skill.name)}`,
    "",
    oneLine(skill.description),
    ...(card
      ? [
          ...(card.when ? ["", oneLine(card.when)] : []),
          "",
          `What it changes: ${oneLine(card.changes)}`,
          "",
          "Right for:",
          ...card.situations.map((text) => `- ${oneLine(text)}`),
          ...(card.notFor.length > 0
            ? ["", "Wrong for:", ...card.notFor.map((text) => `- ${oneLine(text)}`)]
            : []),
          ...(card.closest.length > 0
            ? [
                "",
                "Easily confused with:",
                ...card.closest.map(
                  (entry) => `- ${markdownValue(entry.skill)}: ${oneLine(entry.difference)}`,
                ),
              ]
            : []),
        ]
      : []),
  ].join("\n");
}

function situationText(situation: ScoutSituation): string {
  return [
    "# Situation",
    "",
    `Recipient: ${situation.recipient}`,
    "",
    `Already active skills: ${situation.active.length > 0 ? situation.active.map(markdownValue).join(", ") : "none"}`,
    "",
    ...situation.conversation.map((entry) =>
      markdownData(
        entry.role === "user" ? "Earlier user message" : "Earlier agent reply",
        [],
        entry.text,
      ),
    ),
    markdownData(situation.next.title, [], situation.next.text),
  ].join("\n");
}

/** Ask a model only to choose. Names outside the installed list are discarded. */
export async function scoutSkills(
  target: SkillModel,
  input: {
    skills: readonly Skill[];
    cards: ReadonlyMap<string, SkillCard>;
    situation: ScoutSituation;
    onUsage(usage: Usage, durationMs: number): void;
  },
  signal: AbortSignal,
): Promise<SkillPick[]> {
  const answer = await askForJson(
    target,
    {
      system: [
        scoutPrompt.trim(),
        "## Installed skills",
        ...input.skills.map((skill) => candidate(skill, input.cards.get(skill.name))),
      ].join("\n\n"),
      data: situationText(input.situation),
      cacheKey: "flecten:skill-scout",
      format: SCOUT_FORMAT,
      schema: ScoutAnswerSchema,
      onUsage: input.onUsage,
    },
    signal,
  );
  const known = new Set(input.skills.map((skill) => skill.name));
  const picks = new Map<string, SkillPick>();
  for (const { skill, reason, apply } of answer.candidates)
    if (apply && known.has(skill) && !picks.has(skill))
      picks.set(skill, { name: skill, reason: oneLine(reason) });
  return [...picks.values()];
}
