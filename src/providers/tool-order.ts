import type { ToolSchema } from "./types";

export interface OrderedTools {
  orderedTools: ToolSchema[];
  cacheToolIndex: number;
}

/** Partitions static tools before dynamic (`mcp_` / `deferLoading`) tools for stable prompt prefixes. */
export function orderToolsForCache(tools: readonly ToolSchema[]): OrderedTools {
  if (tools.length === 0) return { orderedTools: [], cacheToolIndex: -1 };
  const staticTools: ToolSchema[] = [];
  const dynamicTools: ToolSchema[] = [];
  for (const tool of tools) {
    if (tool.name.startsWith("mcp_") || tool.deferLoading) dynamicTools.push(tool);
    else staticTools.push(tool);
  }
  dynamicTools.sort((a, b) => a.name.localeCompare(b.name));
  const orderedTools = [...staticTools, ...dynamicTools];
  const cacheToolIndex = staticTools.length > 0 ? staticTools.length - 1 : orderedTools.length - 1;
  return { orderedTools, cacheToolIndex };
}
