import { isObject } from "../util/json";

/** Upgrade shipped defaults; keep deliberate limits and all unrelated settings. */
export function migrateConfig(input: unknown): unknown {
  if (!isObject(input)) return input;
  const version = input.schemaVersion ?? 1;
  if (version !== 1 && version !== 2 && version !== 3 && version !== 4) return input;
  // Retired extensions must neither execute nor prevent an existing project from opening.
  const next: Record<string, unknown> = { ...input };
  delete next.plugins;
  delete next.lsp;
  // Saving writes every default into the file, so a shipped default is raised here, not by a new version.
  const context = input.context;
  if (isObject(context)) {
    const shipped = version === 1 ? [8_000, 24_000] : [24_000];
    if (shipped.some((budget) => budget === context.promptBudget))
      next.context = { ...context, promptBudget: 32_000 };
  }
  if (isObject(input.mcp) && isObject(input.mcp.servers))
    next.mcp = {
      ...input.mcp,
      servers: Object.fromEntries(
        Object.entries(input.mcp.servers).map(([id, server]) => {
          if (!isObject(server)) return [id, server];
          const { maxTools: _, ...rest } = server;
          return [id, rest];
        }),
      ),
    };
  if (version === 4) return next;
  next.schemaVersion = 4;
  if (version <= 2) {
    if (input.maxOutputTokens === 16_384) next.maxOutputTokens = 0;
    if (isObject(input.loop)) {
      const loop = { ...input.loop };
      if (loop.maxTurns === 100) loop.maxTurns = 0;
      if (loop.continuations === 2) loop.continuations = 8;
      next.loop = loop;
    }
  }
  // Pre-0.1.9 releases wrote `{ enabled: false }` as the default before PostHog opt-out shipped.
  // Upgrade that legacy default once; explicit opt-outs saved on schemaVersion 4 stay untouched.
  if (
    version <= 3 &&
    isObject(input.telemetry) &&
    input.telemetry.enabled === false &&
    input.telemetry.endpoint === undefined
  ) {
    next.telemetry = { ...input.telemetry, enabled: true };
  }
  return next;
}
