import { fromMarkdown } from "mdast-util-from-markdown";

/** Accept JSON or a single CommonMark code block, without repairing model data. */
export function parseModelJson(text: string): unknown {
  try {
    return JSON.parse(text.trim()) as unknown;
  } catch (error) {
    const nodes = fromMarkdown(text).children;
    const node = nodes[0];
    if (
      nodes.length === 1 &&
      node?.type === "code" &&
      (node.lang === "json" || node.lang === null) &&
      !node.meta
    )
      return JSON.parse(node.value) as unknown;
    throw error;
  }
}
