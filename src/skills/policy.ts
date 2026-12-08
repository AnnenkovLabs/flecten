import type { Tool, ToolContext } from "../tools/types";
import type { SkillDiscovery } from "./discover";
import type { SkillActivations } from "./tool";

const HARNESS_CONTROL_TOOLS = new Set([
  "skill",
  "tool_catalog",
  "worker",
  "context",
  "criterion",
  "ask_talker",
  "done",
]);

/**
 * Activated skill allowlists narrow the session's normal permissions; they never grant access.
 * Multiple restricted skills union their allowlists so disjoint skills do not deadlock a session,
 * while unrestricted skills never relax active restrictions.
 */
export function skillToolPolicy(
  activations: SkillActivations | undefined,
  skills?: () => SkillDiscovery,
) {
  return (tool: Tool, context: ToolContext): string | undefined => {
    if (HARNESS_CONTROL_TOOLS.has(tool.name)) return undefined;
    const active = activations?.get(context.sessionId);
    if (!active || active.size === 0) return undefined;

    const restrictedNames: string[] = [];
    const allowed = new Set<string>();
    const discovered = skills?.().skills;

    for (const { data } of active.values()) {
      if (discovered) {
        const current = discovered.find((skill) => skill.name === data.name);
        if (!current || current.trust === "untrusted") {
          const hint = current
            ? `skill({ name: ${JSON.stringify(data.name)}, action: "deactivate" })`
            : `skill({ action: "deactivate" })`;
          return `Skill "${data.name}" is no longer trusted. Deactivate it with ${hint} or re-enable trust in settings.`;
        }
      }
      if (data.allowedTools.length === 0) continue;
      restrictedNames.push(data.name);
      for (const name of data.allowedTools) allowed.add(name);
    }

    if (restrictedNames.length === 0 || allowed.has(tool.name)) return undefined;

    const allowedList = [...allowed].join(", ");
    const only = restrictedNames.length === 1 ? restrictedNames[0] : undefined;
    if (only) {
      return `Skill "${only}" does not allow tool "${tool.name}". Allowed tools: ${allowedList}. Deactivate it with skill({ name: ${JSON.stringify(only)}, action: "deactivate" }) when finished, or change its permissions in settings.`;
    }
    return `Active skills (${restrictedNames.join(", ")}) do not allow tool "${tool.name}". Allowed tools: ${allowedList}. Deactivate finished skills with skill({ action: "deactivate" }) before retrying.`;
  };
}
