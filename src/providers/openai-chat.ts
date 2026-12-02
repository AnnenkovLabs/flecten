import type { ModelConfig } from "../config/schema";
import type { Message } from "../core/types";
import { isObject } from "../util/json";
import { streamChatResponse } from "./chat-stream";
import {
  apiModel,
  effectiveParallelTools,
  effortField,
  emptyReasoningValue,
  hasHeader,
  isOpenRouter,
  modelConfig,
  normalizeEffort,
  openAiThinking,
  promptCacheEnabled,
  replayMode,
  requestExtra,
  requestHeaders,
  supportsPromptCacheKey,
  thinkingParam,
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
      content: [{ type: "text", text: message.content }, ...message.images.map(chatMedia)],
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

function tagOpenRouterContent(message: Record<string, unknown>): boolean {
  const { content } = message;
  if (typeof content === "string") {
    if (content.length === 0) return false;
    message.content = [{ type: "text", text: content, cache_control: { type: "ephemeral" } }];
    return true;
  }
  if (!Array.isArray(content)) return false;
  for (let i = content.length - 1; i >= 0; i -= 1) {
    const block = content[i];
    if (!isObject(block)) continue;
    if (block.type === "text" && typeof block.text === "string" && block.text.length === 0) {
      continue;
    }
    content[i] = { ...block, cache_control: { type: "ephemeral" } };
    return true;
  }
  return false;
}

function applyOpenRouterClaudeCache(converted: Record<string, unknown>[], source: Message[]): void {
  let lastNonEphemeral = -1;
  for (let i = source.length - 1; i >= 0; i -= 1) {
    const msg = source[i];
    if (msg?.role === "user" && msg.ephemeral === true) continue;
    lastNonEphemeral = i;
    break;
  }
  if (lastNonEphemeral < 0) return;

  let remaining = 2;
  for (let i = lastNonEphemeral; i >= 0 && remaining > 0; i -= 1) {
    const src = source[i];
    const target = converted[i];
    if (!src || !target) continue;
    if (src.role === "user" && src.ephemeral === true) continue;
    if (i < lastNonEphemeral && src.role !== "user") continue;
    if (tagOpenRouterContent(target)) remaining -= 1;
  }
}

function buildBody(
  request: ModelRequest,
  runtime: ProviderRuntime,
  warn: Warn,
): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  const apiModelId = apiModel(request);
  const effort = request.reasoning;
  const explicitEffort =
    model?.reasoningMode === "effort" ? effortField(runtime, apiModelId, model, effort) : {};
  const hasExplicitEffort = Object.keys(explicitEffort).length > 0;
  const thinking = hasExplicitEffort ? {} : openAiThinking(runtime, effort, model);
  const activeThinkingParam =
    model?.compat?.thinkingParam && model.compat.thinkingParam !== "auto"
      ? model.compat.thinkingParam
      : thinkingParam(runtime);
  const effortPayload = hasExplicitEffort
    ? explicitEffort
    : activeThinkingParam === "none"
      ? effortField(runtime, apiModelId, model, effort)
      : {};
  const openRouterEffort =
    isOpenRouter(runtime) && effort && model?.reasoning !== false
      ? { reasoning: { effort: effort === "none" ? "none" : normalizeEffort(effort, model) } }
      : {};

  const cacheEnabled = promptCacheEnabled(runtime, model);
  const openRouterClaudeCache =
    cacheEnabled &&
    isOpenRouter(runtime) &&
    (apiModelId.toLowerCase().includes("claude") ||
      apiModelId.toLowerCase().startsWith("anthropic/"));

  const strictTools = model?.compat?.strictTools ?? runtime.config.strictTools;
  let orderedTools = request.tools;
  let cacheToolIndex = request.tools.length - 1;
  if (openRouterClaudeCache && request.tools.length > 0) {
    const staticTools = request.tools.filter((tool) => !tool.name.startsWith("mcp_"));
    const mcpTools = request.tools
      .filter((tool) => tool.name.startsWith("mcp_"))
      .sort((a, b) => a.name.localeCompare(b.name));
    if (mcpTools.length > 0 && staticTools.length > 0) {
      orderedTools = [...staticTools, ...mcpTools];
      cacheToolIndex = staticTools.length - 1;
    }
  }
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
              ? { cache_control: { type: "ephemeral" } }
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
            ? [{ type: "text", text: request.system, cache_control: { type: "ephemeral" } }]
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
    applyOpenRouterClaudeCache(convertedMessages, request.messages);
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
    ...thinking,
    ...(isOpenRouter(runtime) ? openRouterEffort : effortPayload),
    ...(parallel === undefined ? {} : { parallel_tool_calls: parallel }),
    ...(cacheEnabled && cacheKey
      ? isOpenRouter(runtime)
        ? { session_id: cacheKey }
        : supportsPromptCacheKey(runtime, model)
          ? { prompt_cache_key: cacheKey }
          : {}
      : {}),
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
    async *stream(request, signal): AsyncGenerator<ModelEvent> {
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
