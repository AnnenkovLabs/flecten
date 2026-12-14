import type { ModelConfig } from "../config/schema";
import { userContentParts } from "../core/inline-images";
import type { Message } from "../core/types";
import { isObject } from "../util/json";
import { streamChatResponse } from "./chat-stream";
import {
  apiModel,
  effectiveParallelTools,
  emptyReasoningValue,
  hasHeader,
  isOpenRouter,
  modelConfig,
  openAiChatThinking,
  promptCacheEnabled,
  promptCacheTtl,
  replayMode,
  requestExtra,
  requestHeaders,
  supportsPromptCacheKey,
} from "./compat";
import { endpoint, postStream } from "./http";
import { chatMedia } from "./input-media";
import { usesCompletionTokens } from "./model-family";
import {
  defaultWarn,
  jsonSchemaFormat,
  openaiSchema,
  strictSchema,
  structuredOutputFormat,
  type Warn,
} from "./schema";
import { orderToolsForCache } from "./tool-order";
import type { ModelEvent, ModelProvider, ModelRequest, ProviderRuntime } from "./types";

function openRouterDetails(message: Message): unknown[] | undefined {
  if (message.role !== "assistant" || !isObject(message.providerData)) return undefined;
  if (message.providerData.kind !== "openrouter") return undefined;
  return Array.isArray(message.providerData.details) ? message.providerData.details : undefined;
}

function convertMessage(
  message: Message,
  runtime: ProviderRuntime,
  request: ModelRequest,
): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  if (message.role === "user") {
    if (!message.images || message.images.length === 0) {
      return { role: "user", content: message.content };
    }
    return {
      role: "user",
      content: userContentParts(message, (text) => ({ type: "text", text }), chatMedia),
    };
  }
  if (message.role === "assistant") {
    const replay = replayMode(runtime, model);
    const details =
      isOpenRouter(runtime) &&
      (model?.compat?.reasoningDetails ?? runtime.config.reasoningDetails) !== "never"
        ? openRouterDetails(message)
        : undefined;
    const empty = request.tools.length > 0 ? emptyReasoningValue(runtime) : undefined;
    const reasoning = message.reasoning.length > 0 ? message.reasoning : empty;
    const field = replay === "alias" ? "reasoning" : "reasoning_content";
    const hasDetails = details !== undefined && details.length > 0;
    return {
      role: "assistant",
      content: message.content.length > 0 ? message.content : null,
      ...(replay !== "never" && reasoning !== undefined && !hasDetails
        ? { [field]: reasoning }
        : {}),
      ...(hasDetails ? { reasoning_details: details } : {}),
      tool_calls:
        message.toolCalls.length > 0
          ? message.toolCalls.map((call) => ({
              id: call.id,
              type: "function",
              ...(call.extraContent === undefined ? {} : { extra_content: call.extraContent }),
              function: {
                name: call.name,
                arguments: JSON.stringify(call.args ?? {}),
              },
            }))
          : undefined,
    };
  }
  return {
    role: "tool",
    tool_call_id: message.toolCallId,
    content: message.content,
  };
}

function maxTokensField(
  model: ModelConfig | undefined,
  modelId: string,
  maxTokens: number,
): Record<string, number> {
  if (model?.maxTokensParameter === "max_tokens") return { max_tokens: maxTokens };
  if (model?.maxTokensParameter === "max_completion_tokens") {
    return { max_completion_tokens: maxTokens };
  }
  if (usesCompletionTokens(modelId)) return { max_completion_tokens: maxTokens };
  return { max_tokens: maxTokens };
}

function cacheControl(ttl: "5m" | "1h"): Record<string, unknown> {
  return ttl === "1h" ? { type: "ephemeral", ttl: "1h" } : { type: "ephemeral" };
}

function tagOpenRouterContent(
  message: Record<string, unknown>,
  control: Record<string, unknown>,
): boolean {
  const { content } = message;
  if (typeof content === "string") {
    if (content.length === 0) return false;
    message.content = [{ type: "text", text: content, cache_control: control }];
    return true;
  }
  if (!Array.isArray(content)) return false;
  for (let i = content.length - 1; i >= 0; i -= 1) {
    const block = content[i];
    if (!isObject(block)) continue;
    if (block.type === "text" && typeof block.text === "string" && block.text.length === 0) {
      continue;
    }
    content[i] = { ...block, cache_control: control };
    return true;
  }
  return false;
}

function applyOpenRouterClaudeCache(
  converted: Record<string, unknown>[],
  source: Message[],
  control: Record<string, unknown>,
): void {
  let lastNonEphemeral = -1;
  for (let i = source.length - 1; i >= 0; i -= 1) {
    const msg = source[i];
    if (msg?.role === "user" && msg.ephemeral === true) continue;
    lastNonEphemeral = i;
    break;
  }
  if (lastNonEphemeral < 0) return;

  let remaining = 2;
  let skipToolGroup = false;
  for (let i = lastNonEphemeral; i >= 0 && remaining > 0; i -= 1) {
    const src = source[i];
    const target = converted[i];
    if (!src || !target) continue;
    if (src.role === "user" && src.ephemeral === true) continue;
    if (skipToolGroup) {
      if (src.role === "tool") continue;
      skipToolGroup = false;
    }
    if (i < lastNonEphemeral && src.role !== "user" && src.role !== "tool") continue;
    if (tagOpenRouterContent(target, control)) {
      remaining -= 1;
      if (src.role === "tool") skipToolGroup = true;
    }
  }
}

function buildBody(
  request: ModelRequest,
  runtime: ProviderRuntime,
  warn: Warn,
): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  const apiModelId = apiModel(request);
  const reasoningPayload = openAiChatThinking(
    runtime,
    model,
    apiModelId,
    request.reasoning,
    request.maxTokens,
  );

  const cacheEnabled = promptCacheEnabled(runtime, model);
  const ttl = promptCacheTtl(runtime, model);
  const control = cacheControl(ttl);
  const openRouterClaudeCache =
    cacheEnabled &&
    isOpenRouter(runtime) &&
    (apiModelId.toLowerCase().includes("claude") ||
      apiModelId.toLowerCase().startsWith("anthropic/"));
  const cacheRetention =
    cacheEnabled && !isOpenRouter(runtime) && supportsPromptCacheKey(runtime, model) && ttl === "1h"
      ? "24h"
      : undefined;

  const strictTools = model?.compat?.strictTools ?? runtime.config.strictTools;
  const { orderedTools, cacheToolIndex } = orderToolsForCache(request.tools);
  const tools =
    orderedTools.length > 0
      ? orderedTools.map((tool, index) => {
          let parameters = openaiSchema(tool.parameters);
          let strict = false;
          if (strictTools) {
            const transformed = strictSchema(parameters);
            parameters = transformed.schema;
            strict = transformed.strict;
            if (!strict) {
              warn(`strict tools disabled for "${tool.name}": ${transformed.reason}`);
            }
          }
          return {
            type: "function",
            function: {
              name: tool.name,
              description: tool.description,
              parameters,
              ...(strict ? { strict: true } : {}),
            },
            ...(openRouterClaudeCache && index === cacheToolIndex
              ? { cache_control: control }
              : {}),
          };
        })
      : undefined;
  const format = request.responseFormat ?? structuredOutputFormat(model);
  const responseFormat = format
    ? { type: "json_schema", json_schema: { name: format.name, ...jsonSchemaFormat(format, warn) } }
    : undefined;
  const hasTools = request.tools.length > 0;
  const parallel = hasTools ? effectiveParallelTools(runtime, model, request) : undefined;
  const cacheKey = request.promptCacheKey || runtime.config.promptCacheKey;
  const streamUsage = model?.compat?.streamUsage ?? runtime.config.streamUsage;
  const dynamicSystem = request.systemDynamic?.trim() ?? "";
  const combinedSystem =
    dynamicSystem.length > 0
      ? request.system.length > 0
        ? `${request.system}\n\n${dynamicSystem}`
        : dynamicSystem
      : request.system;
  const systemMessage: Record<string, unknown> = openRouterClaudeCache
    ? {
        role: "system",
        content: [
          ...(request.system.length > 0
            ? [{ type: "text", text: request.system, cache_control: control }]
            : []),
          ...(dynamicSystem.length > 0 ? [{ type: "text", text: dynamicSystem }] : []),
        ],
      }
    : {
        role:
          (runtime.providerId === "openai" || runtime.baseUrl.includes("api.openai.com")) &&
          usesCompletionTokens(apiModelId)
            ? "developer"
            : "system",
        content: combinedSystem,
      };
  const convertedMessages = request.messages.map((message) =>
    convertMessage(message, runtime, request),
  );
  if (openRouterClaudeCache) {
    applyOpenRouterClaudeCache(convertedMessages, request.messages, control);
  }
  const body: Record<string, unknown> = {
    model: apiModelId,
    messages: [systemMessage, ...convertedMessages],
    tools,
    ...(streamUsage ? { stream_options: { include_usage: true } } : {}),
    ...maxTokensField(model, apiModelId, request.maxTokens),
    ...(request.temperature === undefined || model?.temperature === false
      ? {}
      : { temperature: request.temperature }),
    ...reasoningPayload,
    ...(parallel === undefined ? {} : { parallel_tool_calls: parallel }),
    ...(cacheEnabled && cacheKey
      ? isOpenRouter(runtime)
        ? { session_id: cacheKey }
        : supportsPromptCacheKey(runtime, model)
          ? { prompt_cache_key: cacheKey }
          : {}
      : {}),
    ...(cacheRetention ? { prompt_cache_retention: cacheRetention } : {}),
    ...(hasTools &&
    (request.toolChoice === "required" ||
      request.toolChoice === "none" ||
      request.toolChoice === "auto")
      ? { tool_choice: request.toolChoice }
      : {}),
    ...(responseFormat ? { response_format: responseFormat } : {}),
    ...requestExtra(runtime, model, request),
  };
  body.stream = true;
  return body;
}

export function createOpenAiChat(
  runtime: ProviderRuntime,
  warn: Warn = defaultWarn,
): ModelProvider {
  return {
    id: "openai-chat",
    model: "",
    async *stream(request, signal, onRateLimit): AsyncGenerator<ModelEvent> {
      const model = modelConfig(runtime, request.model);
      const headers = requestHeaders(runtime, model, request);
      if (runtime.apiKey && !hasHeader(headers, "authorization")) {
        headers.authorization = `Bearer ${runtime.apiKey}`;
      }
      const cacheKey = request.promptCacheKey || runtime.config.promptCacheKey;
      if (
        cacheKey &&
        promptCacheEnabled(runtime, model) &&
        !runtime.baseUrl.toLowerCase().includes("api.openai.com") &&
        !hasHeader(headers, "x-session-id")
      ) {
        headers["x-session-id"] = cacheKey;
      }

      const started = Date.now();
      const response = await postStream({
        onRateLimit,
        url: endpoint(runtime.baseUrl, "/chat/completions"),
        headers,
        body: buildBody(request, runtime, warn),
        signal,
        providerId: runtime.providerId,
        model: apiModel(request),
        ...(model?.quotaGroup ? { quotaGroup: model.quotaGroup } : {}),
        ...(runtime.fetch ? { fetch: runtime.fetch } : {}),
        ...(runtime.config.transport?.retries === undefined
          ? {}
          : { retries: runtime.config.transport.retries }),
      });
      yield* streamChatResponse(response, request, runtime, signal, started);
    },
  };
}
