import { createHash } from "node:crypto";
import { stat } from "node:fs/promises";
import { markdownValue } from "../util/markdown";
import { readBuiltinSkillFile } from "./builtin";
import { listSkillResourcesFor, MAX_SKILL_RESOURCES } from "./resources";
import { MAX_SKILL_BYTES, parseSkillFile, type Skill } from "./schema";

export type LoadedSkill =
  | {
      ok: true;
      skill: Skill;
      /** Author text exactly as written below the frontmatter. */
      body: string;
      resources: string[];
      /** Changes with the file or its effective settings. */
      revision: string;
    }
  | { ok: false; error: string };

async function skillText(skill: Skill): Promise<{ text: string } | { error: string }> {
  if (skill.source === "builtin") {
    const bundled = readBuiltinSkillFile(skill.name);
    return bundled === undefined
      ? { error: `Built-in skill "${skill.name}" is unavailable` }
      : { text: bundled };
  }
  try {
    const info = await stat(skill.location);
    if (!info.isFile() || info.size > MAX_SKILL_BYTES)
      return { error: `Skill "${skill.name}" is missing or exceeds ${MAX_SKILL_BYTES / 1024}KB` };
    return { text: await Bun.file(skill.location).text() };
  } catch (error) {
    return {
      error: `Cannot read skill "${skill.name}": ${error instanceof Error ? error.message : String(error)}`,
    };
  }
}

/** Changes only with the file itself, so it can key data shared between projects. */
export async function skillTextRevision(skill: Skill): Promise<string | undefined> {
  const read = await skillText(skill);
  return "text" in read ? createHash("sha256").update(read.text).digest("hex") : undefined;
}

/** Read the current file again, so an edited skill never runs from a stale copy. */
export async function loadSkill(skill: Skill): Promise<LoadedSkill> {
  const read = await skillText(skill);
  if ("error" in read) return { ok: false, error: read.error };
  const parsed = parseSkillFile(read.text, skill.location, skill.directory, {
    source: skill.source,
    trust: skill.trust,
  });
  if (!parsed.skill || parsed.body === undefined)
    return {
      ok: false,
      error: `Skill "${skill.name}" is no longer valid: ${parsed.diagnostics[0]?.message ?? "unknown error"}`,
    };
  if (parsed.skill.name !== skill.name)
    return {
      ok: false,
      error: `Skill "${skill.name}" changed its name to "${parsed.skill.name}"; restart the app`,
    };
  return {
    ok: true,
    skill: parsed.skill,
    body: parsed.body,
    resources: await listSkillResourcesFor(skill),
    revision: createHash("sha256").update(read.text).update(JSON.stringify(skill)).digest("hex"),
  };
}

export function skillMessage(skill: Skill, body: string, resources: string[]): string {
  const lines = [
    "# Skill instructions",
    "",
    `- Name: ${markdownValue(skill.name)}`,
    `- Skill directory: ${markdownValue(skill.directory)}`,
    `- Trust: ${markdownValue(skill.trust)}`,
    ...(skill.version ? [`- Version: ${markdownValue(skill.version)}`] : []),
    ...(skill.allowedTools?.length
      ? [
          `- Allowed tools: ${skill.allowedTools.map(markdownValue).join(", ")}`,
          `- Deactivate when finished: \`skill({ name: ${JSON.stringify(skill.name)}, action: "deactivate" })\``,
        ]
      : []),
    "",
    "Relative paths in this skill are relative to the skill directory.",
    "",
    "## Instructions",
    "",
    body,
  ];
  if (resources.length > 0) {
    lines.push(
      "",
      "## Resources",
      "",
      `Read any listed resource on demand with \`skill({ name: ${JSON.stringify(skill.name)}, resource: "<path>" })\`.`,
      "",
      ...resources.map((path) => `- Path: ${markdownValue(path)}`),
    );
    if (resources.length >= MAX_SKILL_RESOURCES) {
      lines.push(`Resource list capped at ${MAX_SKILL_RESOURCES} files.`);
    }
  }
  return lines.join("\n");
}
