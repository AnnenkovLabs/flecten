// Provider thinking/reasoning wire mapping, aligned with OpenCode and oh-my-pi provider dialects.
import type { ProviderProtection } from "../../shared/provider-protection";
import type { ModelConfig } from "../config/schema";
import { nearestReasoningEffort, type ReasoningEffort } from "../core/types";
import type { ThinkingParam } from "../core/types/reasoning";
import { familyFirstVersion, type ModelVersion, versionFirstVersion } from "./model-family";

export interface ThinkingRuntime {
  providerId: string;
  baseUrl: string;
  config: {
    thinking: "auto" | "enabled" | "disabled";
    thinkingParam: ThinkingParam;
    thinkingKeep: "auto" | "all" | "none";
    clearThinking: "auto" | "keep" | "clear";
    preserveThinking: "auto" | "on" | "off";
    protection?: ProviderProtection | undefined;
  };
}

const DEFAULT_LEVELS: ReasoningEffort[] = ["low", "medium", "high"];
const ANTHROPIC_BUDGET_CEILING = 32_000;
const ALIBABA_BUDGET_CEILING = 64_000;
const BUDGETS: Record<ReasoningEffort, number> = {
  none: 0,
  minimal: 1024,
  low: 2048,
  medium: 8192,
  high: 16384,
  xhigh: 24576,
  max: 32768,
};

function digitsAt(text: string, start: number): string {
  let end = start;
  for (let ch = text[end]; ch !== undefined && ch >= "0" && ch <= "9"; ch = text[end]) {
    end += 1;
  }
  return text.slice(start, end);
}

function versionAfter(id: string, prefix: string): { major: number; minor: number } | undefined {
  for (let at = id.indexOf(prefix); at >= 0; at = id.indexOf(prefix, at + 1)) {
    let pos = at + prefix.length;
    if (id[pos] === "-" || id[pos] === ".") pos += 1;
    const major = digitsAt(id, pos);
    if (!major) continue;
    const next = pos + major.length;
    const sep = id[next];
    const minor = sep === "." || sep === "-" || sep === "p" ? digitsAt(id, next + 1) : "";
    return { major: Number(major), minor: minor ? Number(minor) : 0 };
  }
  return undefined;
}

function hasAny(haystack: string, needles: readonly string[]): boolean {
  return needles.some((needle) => haystack.includes(needle));
}

export function reasoningLevels(model: ModelConfig | undefined): ReasoningEffort[] {
  if (model?.reasoning === false) return [];
  if (model?.reasoningLevels && model.reasoningLevels.length > 0) return model.reasoningLevels;
  return DEFAULT_LEVELS;
}

export function reasoningMode(model: ModelConfig | undefined): ModelConfig["reasoningMode"] {
  return model?.reasoningMode ?? "effort";
}

export function normalizeEffort(
  requested: ReasoningEffort,
  model: ModelConfig | undefined,
  fallbackLevels?: readonly ReasoningEffort[],
): ReasoningEffort {
  const levels =
    model?.reasoningLevels && model.reasoningLevels.length > 0
      ? model.reasoningLevels
      : (fallbackLevels ?? reasoningLevels(model));
  return nearestReasoningEffort(requested, levels) ?? requested;
}

export function budgetFor(
  effort: ReasoningEffort,
  maxTokens: number,
  configuredBudget?: number,
  ceiling?: number,
): number {
  const base = configuredBudget ?? BUDGETS[effort] ?? BUDGETS.medium;
  const target =
    ceiling !== undefined && configuredBudget === undefined ? Math.min(base, ceiling) : base;
  if (target === 0) return 0;
  if (maxTokens <= 1024) return 0;
  return Math.max(1024, Math.min(target, maxTokens - 1024));
}

function fitAlibabaBudget(
  effort: ReasoningEffort,
  maxTokens: number,
  configuredBudget?: number,
): number {
  const base = configuredBudget ?? BUDGETS[effort] ?? BUDGETS.medium;
  const target = Math.min(base, ALIBABA_BUDGET_CEILING);
  if (target <= 0 || maxTokens <= 1) return 0;
  return Math.min(target, maxTokens - 1);
}

function isOpenRouterHost(runtime: { providerId: string; baseUrl: string }): boolean {
  return runtime.providerId === "openrouter" || runtime.baseUrl.includes("openrouter.ai");
}

function isProvider(
  runtime: { providerId: string; baseUrl: string },
  id: string,
  host: string,
): boolean {
  return runtime.providerId === id || runtime.baseUrl.toLowerCase().includes(host);
}

export function thinkingParam(
  runtime: ThinkingRuntime,
  modelId: string,
): Exclude<ThinkingParam, "auto"> {
  if (runtime.config.thinkingParam !== "auto") return runtime.config.thinkingParam;
  const url = runtime.baseUrl.toLowerCase();
  if (
    isProvider(runtime, "deepseek", "deepseek.com") ||
    isProvider(runtime, "moonshotai", "moonshot.") ||
    isProvider(runtime, "zai", "api.z.ai") ||
    url.includes("bigmodel.cn")
  ) {
    return "thinking";
  }
  if (isProvider(runtime, "alibaba", "dashscope") || url.includes("aliyuncs.com")) {
    return "enable_thinking";
  }
  if (isProvider(runtime, "nvidia", "integrate.api.nvidia.com")) {
    return "chat_template_kwargs";
  }
  // Older new-api releases turn reasoning_effort into thinking.type "enabled", which Claude 4.7+
  // answers with 400. They skip reasoning.effort, and newer releases map it to adaptive thinking.
  const gateway = runtime.config.protection?.inspection?.gateway ?? "unknown";
  if (gateway !== "unknown" && claudeAtLeast(modelId, 4, 7)) return "reasoning";
  return "none";
}

function isKimiK3(id: string): boolean {
  return hasAny(id, ["kimi-k3", "kimi.k3"]);
}

function isFixedKimi(id: string): boolean {
  return hasAny(id, ["kimi-k2-thinking", "kimi-k2.7-code", "kimi-k2-7-code"]);
}

function isFixedAlibabaThinking(id: string): boolean {
  return hasAny(id, ["-thinking", "qwq", "deepseek-r1", "minimax-m2", "minimax.m2"]);
}

function isDeepSeekEffortModel(id: string): boolean {
  return hasAny(id, ["deepseek-v4", "deepseek-flash", "deepseek-pro"]);
}

function isAlibabaEffortModel(id: string): boolean {
  const qwen = versionAfter(id, "qwen");
  if (qwen && (qwen.major >= 4 || (qwen.major === 3 && qwen.minor >= 8))) return true;
  if (isDeepSeekEffortModel(id)) return true;
  const glm = versionAfter(id, "glm");
  return glm !== undefined && (glm.major > 5 || (glm.major === 5 && glm.minor >= 2));
}

function isAlibabaBudgetQwen(id: string): boolean {
  if (isFixedAlibabaThinking(id) || isAlibabaEffortModel(id)) return false;
  return hasAny(id, ["qwen3", "qwen-plus", "qwen-flash", "qwen-turbo"]);
}

function mapKimiK3Effort(effort: ReasoningEffort, model: ModelConfig | undefined): ReasoningEffort {
  if (model?.reasoningLevels && model.reasoningLevels.length > 0) {
    return normalizeEffort(effort, model);
  }
  if (effort === "none" || effort === "minimal" || effort === "low") return "low";
  if (effort === "medium" || effort === "high") return "high";
  return "max";
}

function resolvePreserveQwen(runtime: ThinkingRuntime, model: ModelConfig | undefined): boolean {
  const mode = model?.compat?.preserveThinking ?? runtime.config.preserveThinking;
  return mode === "on" || (mode === "auto" && runtime.providerId === "alibaba");
}

function resolveZaiClearThinking(
  runtime: ThinkingRuntime,
  model: ModelConfig | undefined,
): boolean {
  const mode = model?.compat?.clearThinking ?? runtime.config.clearThinking;
  return mode === "keep" || (mode === "auto" && isProvider(runtime, "zai", "api.z.ai"));
}

function resolveMoonshotKeep(runtime: ThinkingRuntime, model: ModelConfig | undefined): boolean {
  const mode = model?.compat?.thinkingKeep ?? runtime.config.thinkingKeep;
  return mode === "all" || (mode === "auto" && isProvider(runtime, "moonshotai", "moonshot."));
}

export function openAiChatThinking(
  runtime: ThinkingRuntime,
  model: ModelConfig | undefined,
  apiModelId: string,
  effort: ReasoningEffort | undefined,
  maxTokens: number,
): Record<string, unknown> {
  if (model?.reasoning === false) return {};
  const thinkingMode = model?.compat?.thinking ?? runtime.config.thinking;
  const explicitDisable = thinkingMode === "disabled" || effort === "none";
  const effectiveEffort = explicitDisable
    ? undefined
    : (effort ?? (thinkingMode === "enabled" ? "medium" : undefined));
  if (!explicitDisable && effectiveEffort === undefined) return {};

  if (isOpenRouterHost(runtime)) {
    if (effectiveEffort === undefined) return { reasoning: { enabled: false } };
    if (model?.reasoningMode === "toggle") return { reasoning: { enabled: true } };
    if (model?.reasoningMode === "budget") {
      const budget = budgetFor(effectiveEffort, maxTokens, model.reasoningBudget);
      return budget > 0 ? { reasoning: { max_tokens: budget } } : {};
    }
    return { reasoning: { effort: normalizeEffort(effectiveEffort, model) } };
  }

  const param =
    model?.compat?.thinkingParam && model.compat.thinkingParam !== "auto"
      ? model.compat.thinkingParam
      : thinkingParam(runtime, model?.canonicalId ?? apiModelId);
  const id = apiModelId.toLowerCase();

  if (param === "enable_thinking") {
    const fixed = isFixedAlibabaThinking(id) && !model?.reasoningLevels?.length;
    if (effectiveEffort === undefined) return fixed ? {} : { enable_thinking: false };
    const payload: Record<string, unknown> = { enable_thinking: true };
    if (resolvePreserveQwen(runtime, model)) payload.preserve_thinking = true;
    if (model?.reasoningMode === "budget" || model?.reasoningBudget !== undefined) {
      const budget = fitAlibabaBudget(effectiveEffort, maxTokens, model?.reasoningBudget);
      if (budget > 0) payload.thinking_budget = budget;
    } else if (
      model?.reasoningMode === "effort" ||
      (model?.reasoningLevels && model.reasoningLevels.length > 0) ||
      isAlibabaEffortModel(id)
    ) {
      const hosted = id.includes("glm") || id.includes("deepseek");
      const fallback: ReasoningEffort[] = hosted ? ["high", "max"] : ["low", "medium", "xhigh"];
      payload.reasoning_effort = normalizeEffort(effectiveEffort, model, fallback);
    } else if (model?.reasoningMode !== "toggle" && isAlibabaBudgetQwen(id)) {
      const budget = fitAlibabaBudget(effectiveEffort, maxTokens);
      if (budget > 0) payload.thinking_budget = budget;
    }
    return payload;
  }

  if (param === "thinking") {
    if (isKimiK3(id)) {
      return { reasoning_effort: mapKimiK3Effort(effectiveEffort ?? "low", model) };
    }
    if (isFixedKimi(id)) {
      const thinking: Record<string, unknown> = { type: "enabled" };
      if (resolveMoonshotKeep(runtime, model)) thinking.keep = "all";
      return { thinking };
    }
    const glm = versionAfter(id, "glm");
    const glm53Plus = glm !== undefined && (glm.major > 5 || (glm.major === 5 && glm.minor >= 3));
    const glm52 = glm !== undefined && glm.major === 5 && glm.minor === 2;
    if (glm53Plus) {
      const thinking: Record<string, unknown> = { type: "enabled" };
      if (resolveZaiClearThinking(runtime, model)) thinking.clear_thinking = false;
      const mapped = normalizeEffort(effectiveEffort ?? "low", model, ["low", "high", "max"]);
      return { thinking, reasoning_effort: mapped };
    }
    if (effectiveEffort === undefined) return { thinking: { type: "disabled" } };
    const thinking: Record<string, unknown> = { type: "enabled" };
    if (resolveMoonshotKeep(runtime, model)) thinking.keep = "all";
    if (resolveZaiClearThinking(runtime, model)) thinking.clear_thinking = false;
    const payload: Record<string, unknown> = { thinking };
    if (glm52) {
      payload.reasoning_effort = normalizeEffort(effectiveEffort, model, ["high", "max"]);
    } else if (
      isDeepSeekEffortModel(id) ||
      model?.reasoningMode === "effort" ||
      (model?.reasoningLevels && model.reasoningLevels.length > 0)
    ) {
      const fallback: ReasoningEffort[] = isDeepSeekEffortModel(id)
        ? ["low", "high", "max"]
        : DEFAULT_LEVELS;
      payload.reasoning_effort = normalizeEffort(effectiveEffort, model, fallback);
    }
    return payload;
  }

  if (param === "chat_template_kwargs") {
    if (hasAny(id, ["minimax-m3", "minimax.m3"])) {
      return {
        chat_template_kwargs: {
          thinking_mode: effectiveEffort === undefined ? "disabled" : "enabled",
        },
      };
    }
    if (id.includes("deepseek") || hasAny(id, ["kimi-k2.6", "kimi-k2-6"])) {
      if (effectiveEffort === undefined) return { chat_template_kwargs: { thinking: false } };
      const kwargs: Record<string, unknown> = { thinking: true };
      if (isDeepSeekEffortModel(id) || model?.reasoningMode === "effort") {
        kwargs.reasoning_effort = normalizeEffort(effectiveEffort, model, ["low", "high", "max"]);
      }
      return { chat_template_kwargs: kwargs };
    }
    if (id.includes("glm")) {
      if (effectiveEffort === undefined)
        return { chat_template_kwargs: { enable_thinking: false } };
      return { chat_template_kwargs: { enable_thinking: true, clear_thinking: false } };
    }
    if (effectiveEffort === undefined) return { chat_template_kwargs: { enable_thinking: false } };
    const kwargs: Record<string, unknown> = { enable_thinking: true };
    if (resolvePreserveQwen(runtime, model)) kwargs.preserve_thinking = true;
    if (isAlibabaEffortModel(id) || model?.reasoningMode === "effort") {
      const qwen = versionAfter(id, "qwen");
      const fallback: ReasoningEffort[] =
        qwen && qwen.major >= 4 ? ["low", "high", "xhigh"] : ["low", "medium", "xhigh"];
      kwargs.reasoning_effort = normalizeEffort(effectiveEffort, model, fallback);
    }
    return { chat_template_kwargs: kwargs };
  }

  const effortField = (value: ReasoningEffort) =>
    param === "reasoning" ? { reasoning: { effort: value } } : { reasoning_effort: value };
  if (effectiveEffort === undefined) {
    return model?.reasoningLevels?.includes("none") ? effortField("none") : {};
  }
  if (reasoningMode(model) === "toggle") return {};
  return effortField(normalizeEffort(effectiveEffort, model));
}

function claudeVersion(modelId: string): ModelVersion | undefined {
  const familyFirst = familyFirstVersion(modelId);
  if (familyFirst && familyFirst.major >= 3 && familyFirst.major <= 10) return familyFirst;
  const versionFirst = versionFirstVersion(modelId);
  return versionFirst && versionFirst.major >= 3 ? versionFirst : undefined;
}

function claudeAtLeast(modelId: string, major: number, minor: number): boolean {
  const version = claudeVersion(modelId);
  if (!version) return false;
  // A longer number after the major version is a snapshot date.
  const actual = (version.minor ?? 0) > 99 ? 0 : (version.minor ?? 0);
  return version.major > major || (version.major === major && actual >= minor);
}

export function isMiniMaxAnthropic(modelId: string): boolean {
  return hasAny(modelId.toLowerCase(), ["minimax-m2", "minimax-m3", "minimax-m4"]);
}

export function isMandatoryMiniMaxThinking(modelId: string): boolean {
  return hasAny(modelId.toLowerCase(), ["minimax-m2", "minimax-m4", "minimax-m3.1"]);
}

export function isAdaptiveAnthropic(modelId: string, model: ModelConfig | undefined): boolean {
  if (model?.reasoningMode === "budget") return false;
  if (model?.reasoningMode === "effort") return true;
  if (isMiniMaxAnthropic(modelId)) return true;
  return claudeAtLeast(modelId, 4, 6);
}

export function mapAnthropicEffort(
  effort: ReasoningEffort,
  model: ModelConfig | undefined,
): Exclude<ReasoningEffort, "none" | "minimal"> {
  const mapped = normalizeEffort(effort, model);
  if (mapped === "none" || mapped === "minimal") return "low";
  return mapped;
}

export function anthropicBudgetFor(
  effort: ReasoningEffort,
  maxTokens: number,
  configuredBudget?: number,
): number {
  return budgetFor(effort, maxTokens, configuredBudget, ANTHROPIC_BUDGET_CEILING);
}

export function geminiThinking(
  modelId: string,
  model: ModelConfig | undefined,
  effort: ReasoningEffort | undefined,
  thinkingMode: "auto" | "enabled" | "disabled" = "auto",
): Record<string, unknown> {
  if (model?.reasoning === false) return {};
  const modeOverride = model?.compat?.thinking ?? thinkingMode;
  const explicitDisable = modeOverride === "disabled" || effort === "none";
  const effectiveEffort = explicitDisable
    ? undefined
    : (effort ?? (modeOverride === "enabled" ? "medium" : undefined));
  if (!explicitDisable && effectiveEffort === undefined) return {};

  const legacyBudget = modelId.toLowerCase().includes("gemini-2.5");
  const mode = model?.reasoningMode ?? (legacyBudget ? "budget" : "effort");
  if (mode === "toggle") {
    return {
      thinkingConfig: {
        includeThoughts: effectiveEffort !== undefined,
        thinkingBudget: effectiveEffort === undefined ? 0 : -1,
      },
    };
  }
  if (mode === "budget") {
    return {
      thinkingConfig: {
        includeThoughts: effectiveEffort !== undefined,
        thinkingBudget:
          effectiveEffort === undefined
            ? 0
            : budgetFor(effectiveEffort, 32_768, model?.reasoningBudget),
      },
    };
  }
  if (effectiveEffort === undefined) {
    return { thinkingConfig: { includeThoughts: false, thinkingLevel: "minimal" } };
  }
  const normalized = normalizeEffort(effectiveEffort, model);
  const level = normalized === "max" ? "high" : normalized === "none" ? "minimal" : normalized;
  return { thinkingConfig: { includeThoughts: true, thinkingLevel: level } };
}
