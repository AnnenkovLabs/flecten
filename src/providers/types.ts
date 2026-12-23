import type { ModelConfig, ProviderConfig, StructuredOutputFormat } from "../config/schema";
import type { Message, ReasoningEffort, ToolCall } from "../core/types";
import type { ProviderResponse } from "./response";
import type { ProviderFetch } from "./transport";

export type StopReason = "end" | "tool_use" | "max_tokens";

export interface ToolSchema {
  name: string;
  description: string;
  parameters: Record<string, unknown>;
  /** Anthropic native deferred tool loading to preserve static tool prefix cache. */
  deferLoading?: boolean;
}

export interface ModelRequest {
  purpose?: "progress";
  model: string;
  system: string;
  /** Optional dynamic system suffix kept outside the static prompt cache breakpoint. */
  systemDynamic?: string;
  messages: Message[];
  tools: ToolSchema[];
  /**
   * Every tool that waits behind `tool_search`, loaded or not; loaded ones are in `tools` too.
   * Only protocols that load tools by reference send it.
   */
  deferredTools?: ToolSchema[];
  maxTokens: number;
  temperature?: number;
  reasoning?: ReasoningEffort;
  variant?: string;
  apiModel?: string;
  /** "required" is sent as "auto" where the model cannot be forced, so a call can be missing. */
  toolChoice?: "auto" | "required" | "none";
  /** Output limit for that "auto" request, where the model can think before its tool call. */
  unforcedMaxTokens?: number;
  parallelToolCalls?: boolean;
  promptCacheKey?: string;
  responseFormat?: StructuredOutputFormat;
  /** Maps model-emitted tool alias names to canonical tool names in `tools`. */
  toolAliases?: Readonly<Record<string, string>>;
}

export type ModelEvent =
  | { type: "response"; response: ProviderResponse }
  | { type: "text"; delta: string }
  | { type: "reasoning"; delta: string }
  | { type: "tool_call"; id: string; name: string; args: unknown; extraContent?: unknown }
  | { type: "provider_data"; data: unknown }
  | {
      type: "tool_call_progress";
      index: number;
      name?: string;
      delta?: string;
    }
  | {
      type: "usage";
      provider?: string;
      model?: string;
      attemptId?: string;
      input: number;
      output: number;
      cached: number;
      reasoning?: number;
      cacheWrite?: number;
    }
  /** Failover moved the request to a fallback model; it comes right before that model's output. */
  | { type: "route"; provider: string; model: string; reason: string }
  | { type: "done"; reason: StopReason; response?: ProviderResponse };

/** Live transport telemetry stays outside the serializable, cacheable request. */
export type OnRateLimit = (attempt: number, delayMs: number) => void;

export interface ModelProvider {
  readonly id: string;
  readonly model: string;
  /** Selected by the trusted provider registry, never by provider response fields. */
  readonly protection?: import("../security/provider-protection").ProviderProtection | undefined;
  stream(
    request: ModelRequest,
    signal: AbortSignal,
    onRateLimit?: OnRateLimit,
  ): AsyncIterable<ModelEvent>;
}

export interface ProviderRuntime {
  providerId: string;
  protocol: ProviderConfig["protocol"];
  baseUrl: string;
  apiKey?: string;
  /** The signed-in account this request runs on; its encrypted reasoning opens nowhere else. */
  account?: string;
  headers: Record<string, string>;
  fetch?: ProviderFetch;
  config: ProviderConfig;
  modelConfig(id: string): ModelConfig | undefined;
}

export interface ActiveProvider {
  id: string;
  protocol: string;
  model: string;
  provider: ModelProvider;
}

export interface ToolCallPayload {
  id: string;
  name: string;
  args: unknown;
}

export type { Message, ToolCall };
