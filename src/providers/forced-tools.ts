// Documented limits on forced tool use, and the tool choice each request can send.
import type { ForcedToolChoice, ModelCompat, ModelConfig, Protocol } from "../config/schema";
import { isObject } from "../util/json";
import { apiModel, modelConfig } from "./compat";
import { findFallbackModel } from "./model-identity";
import type { ModelRequest, ProviderRuntime } from "./types";

/** Claude models that return 400 for `any` and `tool`, whichever platform serves them. */
// https://platform.claude.com/docs/en/agents-and-tools/tool-use/define-tools#forcing-tool-use
// https://platform.claude.com/docs/en/build-with-claude/thinking#configuring-thinking
// ponytail: matched through catalog identity (API id, canonicalId, then settings key). A platform id that none
// resolves needs compat.forcedToolChoice in the model settings until a catalog publishes this limit.
const ALWAYS_THINKING: ModelConfig = {
  compat: { forcedToolChoice: "never", thinkingOff: "unavailable", strictTools: true },
};
const CLAUDE_MODELS: Record<string, ModelConfig> = {
  "claude-fable-5-1": ALWAYS_THINKING,
  "claude-fable-5-2": ALWAYS_THINKING,
  "claude-mythos-5-1": ALWAYS_THINKING,
  "claude-mythos-5-2": ALWAYS_THINKING,
  "claude-opus-5-5": ALWAYS_THINKING,
  "claude-sonnet-5-5": {
    compat: { forcedToolChoice: "never", thinkingOff: "between_tools", strictTools: true },
  },
};

interface EndpointLimits {
  protocols?: Partial<Record<Protocol, ForcedToolChoice>>;
  models?: Record<string, ForcedToolChoice>;
}

const DEEPSEEK: EndpointLimits = {
  protocols: { "openai-chat": "thinking_off", "anthropic-messages": "thinking_off" },
};
const ZHIPU: EndpointLimits = { protocols: { "openai-chat": "never" } };
const MINIMAX: EndpointLimits = {
  protocols: { "anthropic-messages": "never", "openai-responses": "never" },
};
const MOONSHOT: EndpointLimits = {
  models: {
    "kimi-k2.6": "never",
    "kimi-k2.7-code": "never",
    "kimi-k2.7-code-highspeed": "never",
  },
};

/** Limits of a vendor's own API, by host. Other hosts of the same models are not assumed. */
const ENDPOINTS: Record<string, EndpointLimits> = {
  // https://api-docs.deepseek.com/api/create-chat-completion, /guides/anthropic_api
  "api.deepseek.com": DEEPSEEK,
  // https://docs.z.ai/api-reference/llm/chat-completion
  "api.z.ai": ZHIPU,
  "open.bigmodel.cn": ZHIPU,
  // https://platform.minimax.io/docs/api-reference/text-anthropic-api
  "api.minimax.io": MINIMAX,
  "api.minimax.cn": MINIMAX,
  // https://platform.kimi.ai/docs/api/models-overview
  "api.moonshot.ai": MOONSHOT,
  "api.moonshot.cn": MOONSHOT,
  // https://www.alibabacloud.com/help/en/model-studio/qwen-function-calling
  "aliyuncs.com": { protocols: { "openai-chat": "thinking_off" } },
};

/** The entry for the host or its closest listed parent domain. */
function endpointLimits(baseUrl: string): EndpointLimits | undefined {
  const labels = URL.parse(baseUrl)?.hostname.split(".") ?? [];
  for (let at = 0; at < labels.length; at += 1) {
    const domain = labels.slice(at).join(".");
    if (Object.hasOwn(ENDPOINTS, domain)) return ENDPOINTS[domain];
  }
  return undefined;
}

export function documentedClaude(
  request: ModelRequest,
  model: ModelConfig | undefined,
): ModelCompat | undefined {
  for (const id of [apiModel(request), model?.canonicalId, request.model]) {
    const known = id ? findFallbackModel(CLAUDE_MODELS, id) : undefined;
    if (known) return known.compat;
  }
  return undefined;
}

function forcedToolSupport(
  request: ModelRequest,
  runtime: ProviderRuntime,
  model: ModelConfig | undefined,
): ForcedToolChoice {
  const configured = model?.compat?.forcedToolChoice ?? runtime.config.forcedToolChoice;
  if (configured) return configured;
  const claude = documentedClaude(request, model)?.forcedToolChoice;
  if (claude) return claude;
  const limits = endpointLimits(runtime.baseUrl);
  return (
    limits?.models?.[apiModel(request).toLowerCase()] ??
    limits?.protocols?.[runtime.protocol] ??
    "always"
  );
}

export interface ResolvedToolChoice {
  toolChoice?: NonNullable<ModelRequest["toolChoice"]>;
  maxTokens: number;
}

/**
 * The tool choice this model accepts. A call that cannot be forced is requested with "auto",
 * and the caller still validates it, so a missing call stays an error there.
 * `thinking` holds the reasoning fields of the same request body.
 */
export function resolveToolChoice(
  request: ModelRequest,
  runtime: ProviderRuntime,
  thinking: Record<string, unknown>,
): ResolvedToolChoice {
  const { toolChoice, maxTokens } = request;
  if (!toolChoice || request.tools.length === 0) return { maxTokens };
  if (toolChoice !== "required") return { toolChoice, maxTokens };
  const model = modelConfig(runtime, request.model);
  const support = forcedToolSupport(request, runtime, model);
  const mode = model?.compat?.thinking ?? runtime.config.thinking;
  // A model without a documented switch sends no fields here and may still think by default.
  const thinkingOff =
    model?.reasoning === false ||
    ((mode === "disabled" || request.reasoning === "none") && Object.keys(thinking).length > 0);
  const manualThinking =
    runtime.protocol === "anthropic-messages" &&
    isObject(thinking.thinking) &&
    thinking.thinking.type === "enabled";
  if (!manualThinking && (support === "always" || (support === "thinking_off" && thinkingOff)))
    return { toolChoice, maxTokens };
  return { toolChoice: "auto", maxTokens: request.unforcedMaxTokens ?? maxTokens };
}
