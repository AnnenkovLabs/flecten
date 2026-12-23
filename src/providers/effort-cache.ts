// Changing the reasoning level without rewriting the request prefix, on the vendors' own APIs.
// https://platform.claude.com/docs/en/build-with-claude/effort-per-message
// https://developers.openai.com/api/docs/guides/reasoning.md#change-reasoning-mid-conversation
import type { ModelConfig, ProviderConfig } from "../config/schema";
import type { Message } from "../core/types";
import type { SentEffort } from "../core/types/reasoning";
import { claudeFamily, gptMajor } from "./model-family";
import { isAdaptiveAnthropic } from "./thinking";
import type { ModelRequest, ProviderRuntime } from "./types";

/** The first version of each Claude family that accepts a per-message level. */
const CLAUDE_FROM: Record<string, [number, number]> = {
  opus: [5, 0],
  sonnet: [5, 5],
  haiku: [5, 5],
  fable: [5, 1],
  mythos: [5, 1],
};

/** Levels the vendors document for a request that names none. Unlisted models stay unknown. */
const DEFAULT_EFFORT: Record<string, string> = {
  "claude-fable-5-1": "high",
  "claude-fable-5-2": "high",
  "claude-mythos-5-1": "high",
  "claude-mythos-5-2": "high",
  "claude-opus-5": "high",
  "claude-opus-5-5": "medium",
  "claude-opus-5-6": "medium",
  "claude-sonnet-5-5": "high",
  "claude-sonnet-5-6": "medium",
  "claude-haiku-5-5": "medium",
  "gpt-6-sol": "medium",
  "gpt-6-luna": "medium",
  "gpt-6.1-sol": "medium",
  "gpt-6.3-astra": "medium",
};

export function defaultEffort(modelId: string): string | undefined {
  return DEFAULT_EFFORT[modelId];
}

export interface EffortEndpoint {
  protocol: ProviderConfig["protocol"];
  baseUrl: string;
  /** The id the API receives. */
  modelId: string;
  model?: ModelConfig | undefined;
  thinking?: ProviderConfig["thinking"] | undefined;
}

/** Does a new level keep the prompt cache? The request builders and the model picker both ask. */
export function keepsCacheOnEffortChange(target: EffortEndpoint): boolean {
  const { protocol, baseUrl, modelId, model } = target;
  if (model?.reasoning === false) return false;
  if ((model?.compat?.thinking ?? target.thinking) === "disabled") return false;
  const host = URL.parse(baseUrl)?.hostname;
  if (protocol === "openai-responses")
    return (
      model?.compat?.effortUpdates ?? (host === "api.openai.com" && (gptMajor(modelId) ?? 0) >= 6)
    );
  if (protocol !== "anthropic-messages" || host !== "api.anthropic.com") return false;
  const found = claudeFamily(modelId);
  const from = found && CLAUDE_FROM[found.family];
  if (!from || !isAdaptiveAnthropic(modelId, model)) return false;
  const { major, minor = 0 } = found.version;
  // A date in the id is not a minor version.
  return major > from[0] || (major === from[0] && (minor > 99 ? 0 : minor) >= from[1]);
}

/** The request as it would be with `effort` chosen. */
export function withEffort(request: ModelRequest, effort: SentEffort | undefined): ModelRequest {
  const { reasoning: _reasoning, ...rest } = request;
  return effort && effort !== "auto" ? { ...rest, reasoning: effort } : rest;
}

export interface EffortPlan {
  /** Goes into the request's own field, the same for as long as the first message is kept. */
  base: SentEffort;
  /** Level changes, each to be inserted right before its message. */
  updates: Map<Message, string>;
}

/**
 * Derived from the history alone, so every request repeats the earlier bytes. `levelOf` is the
 * level the vendor would run at; undefined when it cannot be written as a per-message change.
 * No plan means the request is sent the plain way.
 */
export function effortPlan(
  request: ModelRequest,
  runtime: ProviderRuntime,
  levelOf: (effort: SentEffort) => string | undefined,
): EffortPlan | undefined {
  const model = runtime.modelConfig(request.model);
  const supported = keepsCacheOnEffortChange({
    protocol: runtime.protocol,
    baseUrl: runtime.baseUrl,
    modelId: request.apiModel ?? request.model,
    model,
    thinking: runtime.config.thinking,
  });
  // A variant that fixes its own level overrides what the messages recorded.
  if (!supported || (request.variant && model?.variants?.[request.variant]?.reasoning)) return;
  const records = request.messages.flatMap((message) =>
    message.role === "user" &&
    message.effort &&
    (message.effort === "auto" || levelOf(message.effort))
      ? [{ message, effort: message.effort }]
      : [],
  );
  const [first, ...later] = records;
  if (!first) return;
  let level = levelOf(first.effort);
  const updates = new Map<Message, string>();
  for (const { message, effort } of later) {
    const next = levelOf(effort);
    if (!next || next === level) continue;
    updates.set(message, next);
    level = next;
  }
  // Back to "auto" on a model with no documented default: only the plain request can say that.
  if (level && !levelOf((later.at(-1) ?? first).effort)) return;
  return { base: first.effort, updates };
}
