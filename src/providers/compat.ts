import { randomUUID } from "node:crypto";
import packageJson from "../../package.json";
import type { ModelConfig } from "../config/schema";

export const CLIENT_USER_AGENT = `flecten/${packageJson.version}`;

export {
  anthropicBudgetFor,
  budgetFor,
  geminiThinking,
  isAdaptiveAnthropic,
  isMandatoryMiniMaxThinking,
  isMiniMaxAnthropic,
  mapAnthropicEffort,
  normalizeEffort,
  openAiChatThinking,
  reasoningLevels,
  reasoningMode,
  thinkingParam,
} from "./thinking";

export function modelConfig(
  runtime: { modelConfig(id: string): ModelConfig | undefined },
  model: string,
): ModelConfig | undefined {
  return runtime.modelConfig(model);
}

export function apiModel(request: { model: string; apiModel?: string }): string {
  return request.apiModel ?? request.model;
}

export function variantOf(
  model: ModelConfig | undefined,
  request: { variant?: string },
): ModelConfig["variants"] extends Record<string, infer V> | undefined ? V | undefined : never {
  return request.variant ? model?.variants?.[request.variant] : undefined;
}

export function isOpenCode(runtime: { providerId?: string; baseUrl?: string }): boolean {
  if (runtime.providerId === "opencode" || runtime.providerId === "opencode-go") return true;
  if (!runtime.baseUrl) return false;
  try {
    const host = new URL(runtime.baseUrl).hostname.toLowerCase();
    return host === "opencode.ai" || host.endsWith(".opencode.ai");
  } catch {
    return false;
  }
}

export function requestHeaders(
  runtime: {
    headers: Record<string, string>;
    providerId?: string;
    baseUrl?: string;
    config?: { promptCacheKey?: string | undefined };
  },
  model: ModelConfig | undefined,
  request: { variant?: string; promptCacheKey?: string | undefined },
): Record<string, string> {
  const variant = variantOf(model, request);
  const headers: Record<string, string> = {
    ...runtime.headers,
    ...model?.headers,
    ...variant?.headers,
  };
  if (isOpenCode(runtime)) {
    // OpenCode Go rejects inference requests without a per-conversation session ID and client User-Agent.
    if (!hasHeader(headers, "x-opencode-session")) {
      headers["x-opencode-session"] =
        request.promptCacheKey || runtime.config?.promptCacheKey || `flecten:${randomUUID()}`;
    }
    if (!hasHeader(headers, "user-agent")) {
      headers["user-agent"] = CLIENT_USER_AGENT;
    }
  }
  return headers;
}

export function hasHeader(headers: Record<string, string>, name: string): boolean {
  const needle = name.toLowerCase();
  return Object.keys(headers).some((key) => key.toLowerCase() === needle);
}

export function supportsPromptCacheKey(
  runtime: { providerId: string; baseUrl: string; config: { promptCacheKey?: string | undefined } },
  model: ModelConfig | undefined,
): boolean {
  if (runtime.config.promptCacheKey) return true;
  if (model?.promptCache === true || model?.compat?.promptCaching === true) return true;
  if (runtime.providerId === "openai") return true;
  const url = runtime.baseUrl.toLowerCase();
  return (
    url.includes("api.openai.com") ||
    url.includes("chatgpt.com") ||
    url.includes("openai.azure.com")
  );
}

export function requestExtra(
  runtime: { config: { extraBody?: Record<string, unknown> | undefined } },
  model: ModelConfig | undefined,
  request: { variant?: string },
): Record<string, unknown> {
  const variant = variantOf(model, request);
  return { ...runtime.config.extraBody, ...model?.extraBody, ...variant?.body };
}

export function effectiveParallelTools(
  runtime: { config: { parallelToolCalls?: boolean | undefined } },
  model: ModelConfig | undefined,
  request?: { parallelToolCalls?: boolean | undefined },
): boolean | undefined {
  return model?.parallelToolCalls ?? runtime.config.parallelToolCalls ?? request?.parallelToolCalls;
}

export function promptCacheEnabled(
  runtime: { config: { promptCaching: boolean } },
  model: ModelConfig | undefined,
): boolean {
  const caching = model?.compat?.promptCaching ?? runtime.config.promptCaching;
  return caching && model?.promptCache !== false;
}

export function promptCacheTtl(
  runtime: { config: { promptCacheTtl?: "5m" | "1h" | undefined } },
  model: ModelConfig | undefined,
): "5m" | "1h" {
  return model?.compat?.promptCacheTtl ?? runtime.config.promptCacheTtl ?? "5m";
}

export function modelHeaders(
  model: ModelConfig | undefined,
  variant: { headers?: Record<string, string> } | undefined,
  base: Record<string, string> = {},
): Record<string, string> {
  return { ...base, ...model?.headers, ...variant?.headers };
}

export function isOpenRouter(runtime: { providerId: string; baseUrl: string }): boolean {
  return runtime.providerId === "openrouter" || runtime.baseUrl.includes("openrouter.ai");
}

export function replayMode(
  runtime: {
    providerId: string;
    baseUrl: string;
    config: { reasoningReplay: "auto" | "always" | "never" | "alias" };
  },
  model?: ModelConfig,
): "always" | "never" | "alias" {
  const configured = model?.compat?.reasoningReplay ?? runtime.config.reasoningReplay;
  if (configured !== "auto") return configured;
  if (runtime.providerId === "groq" || runtime.providerId === "cerebras") return "alias";
  return "always";
}

export function emptyReasoningValue(runtime: {
  providerId: string;
  baseUrl: string;
}): string | undefined {
  if (runtime.providerId === "deepseek" || runtime.baseUrl.includes("deepseek")) return "";
  if (runtime.providerId === "moonshotai" || runtime.baseUrl.includes("moonshot")) return " ";
  return undefined;
}
