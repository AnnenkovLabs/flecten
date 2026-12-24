import type { HarnessConfig } from "../config/schema";
import type { Usage } from "../core/types";
import { createProvider } from "../providers/registry";
import { maxOutputTokens } from "./provider-state";
import type { SmallTasksTarget } from "./small-tasks";

export async function completeAuxiliary(
  config: HarnessConfig,
  target: SmallTasksTarget,
  system: string,
  input: string,
  signal: AbortSignal,
  limits?: { maxTokens: number; maxText: number },
) {
  const selected: HarnessConfig = {
    ...config,
    ...target,
    variant: target.variant,
    failover: { enabled: false, providers: [] },
  };
  const { provider } = createProvider(selected);
  const started = Date.now();
  let text = "";
  let usage: Usage | undefined;
  for await (const event of provider.stream(
    {
      model: target.model,
      ...(target.reasoning ? { reasoning: target.reasoning } : {}),
      ...(target.variant ? { variant: target.variant } : {}),
      system,
      tools: [],
      maxTokens: Math.min(limits?.maxTokens ?? Infinity, maxOutputTokens(selected)),
      messages: [{ role: "user", content: input }],
    },
    signal,
  )) {
    if (event.type === "text") {
      text += event.delta;
      if (limits && text.length > limits.maxText) break;
    } else if (event.type === "usage") {
      usage = {
        input: event.input,
        output: event.output,
        cached: event.cached,
        ...(event.cacheWrite === undefined ? {} : { cacheWrite: event.cacheWrite }),
      };
    }
  }
  signal.throwIfAborted();
  return { text, usage, durationMs: Date.now() - started };
}
