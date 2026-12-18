import { createHash } from "node:crypto";
import { stat } from "node:fs/promises";
import { z } from "zod";
import type { ToolResult } from "../core/types";
import { defineTool, type Tool } from "../tools/types";
import { markdownValue } from "../util/markdown";
import { readBuiltinSkillFile } from "./builtin";
import { readSkillResource } from "./resource";
import { listSkillResourcesFor, MAX_SKILL_RESOURCES } from "./resources";
import { MAX_SKILL_BYTES, parseSkillFile, type Skill, type SkillTrust } from "./schema";

export interface SkillActivationData {
  kind: "skill";
  name: string;
  directory: string;
  resources: string[];
  trust: SkillTrust;
  allowedTools: string[];
  version?: string;
  reused: boolean;
}

export interface SkillDeactivationData {
  kind: "skill-deactivate";
  names: string[];
  all: boolean;
}

export interface CachedActivation {
  revision: string;
  data: Omit<SkillActivationData, "reused">;
}

function alreadyActiveMessage(data: Omit<SkillActivationData, "reused">): string {
  const lines = [
    `Skill "${data.name}" is already active in this session (unchanged since last load). Follow the previously loaded instructions.`,
    ...(data.allowedTools.length > 0
      ? [
          `Allowed tools: ${data.allowedTools.join(", ")}. Deactivate with \`skill({ name: ${JSON.stringify(data.name)}, action: "deactivate" })\` when finished.`,
        ]
      : []),
    ...(data.resources.length > 0
      ? [
          `Resources remain readable via \`skill({ name: ${JSON.stringify(data.name)}, resource: "<path>" })\`.`,
        ]
      : []),
  ];
  return lines.join("\n");
}

function skillMessage(skill: Skill, body: string, resources: string[]): string {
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

function activationData(skill: Skill, resources: string[]): Omit<SkillActivationData, "reused"> {
  return {
    kind: "skill",
    name: skill.name,
    directory: skill.directory,
    resources,
    trust: skill.trust,
    allowedTools: skill.allowedTools ?? [],
    ...(skill.version ? { version: skill.version } : {}),
  };
}

async function runSkillResource(
  skill: Skill,
  resourcePath: string,
  activations: SkillActivations,
  sessionId: string,
): Promise<ToolResult> {
  if (skill.allowedTools?.length && !activations.get(sessionId)?.has(skill.name)) {
    return {
      ok: false,
      output: "",
      error: `Activate skill "${skill.name}" with skill({ name: ${JSON.stringify(skill.name)} }) before reading its resources.`,
    };
  }
  try {
    const resource = await readSkillResource(skill, resourcePath);
    const header = [
      "# Skill resource",
      "",
      `- Skill: ${markdownValue(skill.name)}`,
      `- Path: ${markdownValue(resource.path)}`,
      ...(resource.truncated ? ["- Note: content truncated to 256 KiB."] : []),
      "",
    ].join("\n");
    return {
      ok: true,
      output: `${header}${resource.text}`,
      data: {
        kind: "skill-resource",
        name: skill.name,
        path: resource.path,
        truncated: resource.truncated,
      },
    };
  } catch (error) {
    return {
      ok: false,
      output: "",
      error: `Cannot read resource "${resourcePath}" in skill "${skill.name}": ${error instanceof Error ? error.message : String(error)}`,
    };
  }
}

function runDeactivate(
  name: string | undefined,
  resourcePath: string | undefined,
  activations: SkillActivations,
  sessionId: string,
): ToolResult {
  if (resourcePath !== undefined) {
    return { ok: false, output: "", error: 'Cannot combine "resource" with action "deactivate".' };
  }
  const session = activations.get(sessionId);
  if (name === undefined) {
    const removed = session ? [...session.keys()] : [];
    activations.delete(sessionId);
    const output =
      removed.length > 0
        ? `Deactivated all active skills: ${removed.join(", ")}. Skill tool restrictions are cleared.`
        : "No skills are currently active.";
    return {
      ok: true,
      output,
      data: { kind: "skill-deactivate", names: removed, all: true } satisfies SkillDeactivationData,
    };
  }
  if (session?.delete(name)) {
    if (session.size === 0) activations.delete(sessionId);
    const remaining = session && session.size > 0 ? [...session.keys()] : [];
    const suffix =
      remaining.length > 0
        ? ` Still active: ${remaining.join(", ")}.`
        : " No skills remain active.";
    return {
      ok: true,
      output: `Deactivated skill "${name}".${suffix}`,
      data: { kind: "skill-deactivate", names: [name], all: false } satisfies SkillDeactivationData,
    };
  }
  const active = session ? [...session.keys()] : [];
  const suffix = active.length > 0 ? ` Active skills: ${active.join(", ")}.` : "";
  return {
    ok: true,
    output: `Skill "${name}" is not currently active.${suffix}`,
    data: { kind: "skill-deactivate", names: [], all: false } satisfies SkillDeactivationData,
  };
}

async function runSkill(
  args: {
    name?: string | undefined;
    action?: "activate" | "deactivate" | undefined;
    resource?: string | undefined;
  },
  byName: Map<string, Skill>,
  activations: SkillActivations,
  sessionId: string,
): Promise<ToolResult> {
  if (args.action === "deactivate") {
    return runDeactivate(args.name, args.resource, activations, sessionId);
  }
  const name = args.name;
  if (!name) {
    return {
      ok: false,
      output: "",
      error: 'Skill "name" is required to activate a skill or read a resource.',
    };
  }
  const skill = byName.get(name);
  if (!skill) {
    return { ok: false, output: "", error: `Unknown skill: ${name}` };
  }

  if (skill.trust === "untrusted") {
    return {
      ok: false,
      output: "",
      error: `Skill "${name}" is not trusted. Enable trust in skill settings before loading its instructions.`,
      data: { kind: "permission" },
    };
  }

  if (args.resource !== undefined) {
    return runSkillResource(skill, args.resource, activations, sessionId);
  }

  let text: string;
  if (skill.source === "builtin") {
    const bundled = readBuiltinSkillFile(skill.name);
    if (bundled === undefined) {
      return { ok: false, output: "", error: `Built-in skill "${name}" is unavailable` };
    }
    text = bundled;
  } else {
    try {
      const info = await stat(skill.location);
      if (!info.isFile() || info.size > MAX_SKILL_BYTES) {
        return {
          ok: false,
          output: "",
          error: `Skill "${name}" is missing or exceeds ${MAX_SKILL_BYTES / 1024}KB`,
        };
      }
      text = await Bun.file(skill.location).text();
    } catch (error) {
      return {
        ok: false,
        output: "",
        error: `Cannot read skill "${name}": ${error instanceof Error ? error.message : String(error)}`,
      };
    }
  }

  const revision = createHash("sha256").update(text).update(JSON.stringify(skill)).digest("hex");
  let session = activations.get(sessionId);
  const existing = session?.get(name);
  if (existing?.revision === revision) {
    return {
      ok: true,
      output: alreadyActiveMessage(existing.data),
      data: { ...existing.data, reused: true } satisfies SkillActivationData,
    };
  }

  const parsed = parseSkillFile(text, skill.location, skill.directory, {
    source: skill.source,
    trust: skill.trust,
  });
  if (!parsed.skill || parsed.body === undefined) {
    return {
      ok: false,
      output: "",
      error: `Skill "${name}" is no longer valid: ${parsed.diagnostics[0]?.message ?? "unknown error"}`,
    };
  }
  if (parsed.skill.name !== name) {
    return {
      ok: false,
      output: "",
      error: `Skill "${name}" changed its name to "${parsed.skill.name}"; restart the app`,
    };
  }

  const resources = await listSkillResourcesFor(skill);
  const current = parsed.skill;
  const output = skillMessage(current, parsed.body, resources);
  const data = activationData(current, resources);
  if (!session) {
    session = new Map();
    activations.set(sessionId, session);
  }
  session.set(name, { data, revision });
  return {
    ok: true,
    output,
    data: { ...data, reused: false } satisfies SkillActivationData,
  };
}

export type SkillActivations = Map<string, Map<string, CachedActivation>>;

export function createSkillTool(
  skills: Skill[],
  activations: SkillActivations = new Map(),
): Tool | undefined {
  if (skills.length === 0) return undefined;
  const byName = new Map(skills.map((skill) => [skill.name, skill]));
  const names = [...byName.keys()] as [string, ...string[]];

  return defineTool({
    name: "skill",
    source: "skill",
    mutating: true,
    description:
      'Load an installed Agent Skill\'s instructions, read one of its bundled resource files via `resource`, or deactivate an active skill with `action: "deactivate"` to release its `allowed-tools` restriction.',
    schema: z
      .object({
        name: z
          .enum(names)
          .optional()
          .describe(
            'Skill name from the Available skills catalog (required for activate/resource; omit with action: "deactivate" to deactivate all active skills)',
          ),
        action: z
          .enum(["activate", "deactivate"])
          .optional()
          .describe(
            'Defaults to "activate". Pass "deactivate" when finished with a skill to unload it and release its allowed-tools restriction.',
          ),
        resource: z
          .string()
          .min(1)
          .max(1024)
          .optional()
          .describe("Optional relative resource path from the skill's Resources list to read"),
      })
      .superRefine((args, context) => {
        if (args.action !== "deactivate" && !args.name)
          context.addIssue({
            code: "custom",
            path: ["name"],
            message: "Specify a skill to activate or read.",
          });
        if (args.action === "deactivate" && args.resource !== undefined)
          context.addIssue({
            code: "custom",
            path: ["resource"],
            message: "Omit resource when deactivating a skill.",
          });
      }),
    execute: (args, context) => runSkill(args, byName, activations, context.sessionId),
  });
}
