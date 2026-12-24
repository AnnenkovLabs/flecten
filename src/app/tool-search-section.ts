import groupsPrompt from "../../prompts/tool-search-groups.md" with { type: "text" };
import sectionPrompt from "../../prompts/tool-search-section.md" with { type: "text" };
import type { PromptSection } from "../core/prompt";
import type { ToolRegistry } from "../tools/registry";
import { TOOL_SEARCH } from "../tools/tool-search";
import type { Tool } from "../tools/types";

const SHOWN_GROUPS = 2;
/** Grab bags whose name says nothing about what is in them. */
const CATCH_ALL = new Set(["flecten", "other"]);

/** Servers the user connected come first, then the groups holding the most. */
function telling(waiting: readonly Tool[]): [string, Tool[]][] {
  const groups = new Map<string, Tool[]>();
  for (const tool of waiting) {
    const group = tool.group ?? "other";
    groups.set(group, [...(groups.get(group) ?? []), tool]);
  }
  const rank = ([group, tools]: [string, Tool[]]) =>
    tools[0]?.source === "mcp" ? 0 : CATCH_ALL.has(group) ? 2 : 1;
  return [...groups]
    .sort((a, b) => rank(a) - rank(b) || b[1].length - a[1].length || a[0].localeCompare(b[0]))
    .slice(0, SHOWN_GROUPS);
}

function line([group, tools]: [string, Tool[]]): string {
  const first = tools[0];
  if (!first) return "";
  // A server writes its own descriptions, so they stay out of the system prompt.
  if (first.source === "mcp")
    return `- ${group}, a connected server, for example \`${first.name}\`.`;
  const purpose = first.description.split("\n")[0]?.split(". ")[0] ?? "";
  return `- ${group}, for example \`${first.name}\`: ${purpose.endsWith(".") ? purpose : `${purpose}.`}`;
}

/** Present while something waits behind `tool_search` in this chat. */
export function toolSearchSection(
  tools: ToolRegistry,
  frontier: boolean,
): PromptSection | undefined {
  if (!tools.get(TOOL_SEARCH)) return undefined;
  // Frontier models read the names well; the others are shown what some groups are for.
  const groups = frontier ? [] : telling(tools.waitingTools().filter((tool) => !tool.opensWith));
  const shown = groups.length
    ? `\n\n${groupsPrompt.trim().replace("{{groups}}", () => groups.map(line).join("\n"))}`
    : "";
  return {
    id: "tool-search",
    text: `${sectionPrompt.trim()}${shown}`,
    required: true,
    sessionFrozen: true,
  };
}
