/** Internal Talker/Worker coordination tools hidden from the user-facing activity trace. */
export const INTERNAL_COORDINATION_TOOLS: ReadonlySet<string> = new Set([
  "worker",
  "ask_talker",
  "criterion",
  "context",
]);

export function isInternalCoordinationTool(name: string | undefined): boolean {
  return name !== undefined && INTERNAL_COORDINATION_TOOLS.has(name);
}
