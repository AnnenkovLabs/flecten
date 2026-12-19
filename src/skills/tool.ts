import { z } from "zod";
import type { SkillReference } from "../../shared/skills";
import type { SkillDelivery } from "../core/skills/types";
import type { ToolResult } from "../core/types";
import { defineTool, type Tool } from "../tools/types";
import { markdownValue } from "../util/markdown";
import { loadSkill, skillMessage } from "./load";
import { readSkillResource } from "./resource";
import type { Skill, SkillTrust } from "./schema";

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

export interface SkillNeedData {
  kind: "skill-need";
  references: SkillReference[];
}

export type SkillFinder = (
  sessionId: string,
  need: string,
  signal: AbortSignal,
) => Promise<SkillDelivery | undefined>;

export interface SkillDeactivationData {
  kind: "skill-deactivate";
  names: string[];
  all: boolean;
}

export interface CachedActivation {
  revision: string;
  /** Added by the harness as a message, which it restores when compaction removes it. */
  delivered?: boolean;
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

/** A separate request compares the need with every installed skill and returns the matches. */
async function runNeed(
  need: string,
  sessionId: string,
  signal: AbortSignal,
  find: SkillFinder | undefined,
): Promise<ToolResult> {
  if (!find)
    return {
      ok: false,
      output: "",
      error: "Search by need is unavailable here. Load a skill by name.",
    };
  try {
    const found = await find(sessionId, need, signal);
    return {
      ok: true,
      output:
        found?.text ?? "No installed skill covers this need. Continue with your own approach.",
      data: { kind: "skill-need", references: found?.references ?? [] } satisfies SkillNeedData,
    };
  } catch (error) {
    signal.throwIfAborted();
    return {
      ok: false,
      output: "",
      error: `Skill search failed: ${error instanceof Error ? error.message : String(error)}. Load a skill by name or continue without one.`,
    };
  }
}

async function runSkill(
  args: {
    name?: string | undefined;
    need?: string | undefined;
    action?: "activate" | "deactivate" | undefined;
    resource?: string | undefined;
  },
  byName: Map<string, Skill>,
  activations: SkillActivations,
  sessionId: string,
  signal: AbortSignal,
  find: SkillFinder | undefined,
): Promise<ToolResult> {
  if (args.need !== undefined) return runNeed(args.need, sessionId, signal, find);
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

  const loaded = await loadSkill(skill);
  if (!loaded.ok) return { ok: false, output: "", error: loaded.error };
  const existing = activations.get(sessionId)?.get(name);
  if (existing?.revision === loaded.revision) {
    return {
      ok: true,
      output: alreadyActiveMessage(existing.data),
      data: { ...existing.data, reused: true } satisfies SkillActivationData,
    };
  }
  const data = activationData(loaded.skill, loaded.resources);
  activate(activations, sessionId, { data, revision: loaded.revision });
  return {
    ok: true,
    output: skillMessage(loaded.skill, loaded.body, loaded.resources),
    data: { ...data, reused: false } satisfies SkillActivationData,
  };
}

/** The model did not choose the skill's tool limits, so a delivered skill does not impose them. */
export function deliveredActivation(
  { revision, version, ...data }: SkillReference,
  delivered: boolean,
): CachedActivation {
  return {
    revision,
    data: { kind: "skill", ...data, allowedTools: [], ...(version ? { version } : {}) },
    ...(delivered ? { delivered: true } : {}),
  };
}

export function activate(
  activations: SkillActivations,
  sessionId: string,
  activation: CachedActivation,
): void {
  const session = activations.get(sessionId) ?? new Map<string, CachedActivation>();
  session.set(activation.data.name, activation);
  activations.set(sessionId, session);
}

export type SkillActivations = Map<string, Map<string, CachedActivation>>;

export function createSkillTool(
  skills: Skill[],
  activations: SkillActivations = new Map(),
  find?: SkillFinder,
): Tool | undefined {
  if (skills.length === 0) return undefined;
  const byName = new Map(skills.map((skill) => [skill.name, skill]));
  const names = [...byName.keys()] as [string, ...string[]];

  return defineTool({
    name: "skill",
    source: "skill",
    mutating: true,
    description:
      'Load an installed Agent Skill\'s instructions by `name`, describe know-how you lack via `need` to get the best matching skills, read a bundled resource file via `resource`, or release an active skill with `action: "deactivate"`.',
    schema: z
      .object({
        name: z
          .enum(names)
          .optional()
          .describe(
            'Skill name from the Available skills catalog (required for activate/resource; omit with action: "deactivate" to deactivate all active skills)',
          ),
        need: z
          .string()
          .trim()
          .min(1)
          .max(2000)
          .optional()
          .describe(
            "The know-how your next step needs, in one or two sentences. Use it alone, when no skill name is an obvious match.",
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
        if (args.need !== undefined) {
          if (args.name || args.action || args.resource)
            context.addIssue({
              code: "custom",
              path: ["need"],
              message: "Use need alone, without name, action or resource.",
            });
          return;
        }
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
    execute: (args, context) =>
      runSkill(args, byName, activations, context.sessionId, context.signal, find),
  });
}
