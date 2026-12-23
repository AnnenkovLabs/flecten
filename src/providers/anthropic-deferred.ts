// Native tool loading: waiting tools go out with `defer_loading`, and a load is a
// `tool_reference` in the history, so the cached prefix survives it.
// https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool#custom-tool-search-implementation
import type { ModelConfig } from "../config/schema";
import { apiModel } from "./compat";
import { claudeFamily, versionFirstVersion } from "./model-family";
import type { ModelRequest, ToolSchema } from "./types";

/** Claude 4.5 and later load tools by reference. */
function loadsByReference(modelId: string): boolean {
  const version = claudeFamily(modelId)?.version ?? versionFirstVersion(modelId);
  if (!version) return false;
  // A date in the minor position, as in `claude-sonnet-4-20250514`, is not a minor version.
  const minor = (version.minor ?? 0) > 99 ? 0 : (version.minor ?? 0);
  return version.major > 4 || (version.major === 4 && minor >= 5);
}

function firstParty(baseUrl: string): boolean {
  try {
    return new URL(baseUrl).hostname.toLowerCase() === "api.anthropic.com";
  } catch {
    return false;
  }
}

/** The tools to send and the names a `tool_reference` may point at. */
export function anthropicTools(
  request: ModelRequest,
  baseUrl: string,
  model: ModelConfig | undefined,
): { tools: ToolSchema[]; references: ReadonlySet<string> } {
  const deferred = request.deferredTools ?? [];
  const native =
    model?.compat?.deferTools ?? (firstParty(baseUrl) && loadsByReference(apiModel(request)));
  if (!native || !deferred.length) return { tools: request.tools, references: new Set() };
  const waiting = new Set(deferred.map((tool) => tool.name));
  const references = new Set(
    request.messages.flatMap((message) =>
      message.role === "tool" ? (message.loadedTools ?? []).filter((n) => waiting.has(n)) : [],
    ),
  );
  // Loaded, with no reference left in the history after compaction: an ordinary tool now.
  const plain = new Set(
    request.tools
      .filter((tool) => waiting.has(tool.name) && !references.has(tool.name))
      .map((tool) => tool.name),
  );
  return {
    references,
    tools: [
      ...request.tools.filter((tool) => !waiting.has(tool.name) || plain.has(tool.name)),
      ...deferred
        .filter((tool) => !plain.has(tool.name))
        .map((tool) => ({ ...tool, deferLoading: true })),
    ],
  };
}
