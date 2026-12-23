import { userContentParts } from "../core/inline-images";
import type { Message } from "../core/types";
import type { SentEffort } from "../core/types/reasoning";
import { isObject } from "../util/json";
import {
  apiModel,
  effectiveParallelTools,
  isOpenRouter,
  modelConfig,
  normalizeEffort,
  promptCacheEnabled,
  promptCacheTtl,
  requestExtra,
  supportsPromptCacheKey,
} from "./compat";
import { defaultEffort, effortPlan, withEffort } from "./effort-cache";
import { resolveToolChoice } from "./forced-tools";
import { responsesMedia } from "./input-media";
import {
  jsonSchemaFormat,
  openaiSchema,
  strictSchema,
  structuredOutputFormat,
  type Warn,
} from "./schema";
import { orderToolsForCache } from "./tool-order";
import type { ModelRequest, ProviderRuntime } from "./types";

/** Encrypted reasoning and item ids only mean something to the account that produced them. */
function responseItems(message: Message, account: string | undefined): unknown[] | undefined {
  if (message.role !== "assistant" || !isObject(message.providerData)) return undefined;
  if (message.providerData.kind !== "openai-responses") return undefined;
  const items = message.providerData.items;
  if (!Array.isArray(items)) return undefined;
  if (message.providerData.account === account) return items;
  return items.flatMap((item) => {
    if (!isObject(item) || item.type === "reasoning") return [];
    const { id: _id, ...kept } = item;
    return [kept];
  });
}

function isAssistantOutputItem(item: Record<string, unknown>): boolean {
  return (
    item.type !== "reasoning" &&
    item.type !== "function_call_output" &&
    item.type !== "configuration_update" &&
    item.role !== "user"
  );
}

/** Strips trailing or orphaned reasoning items that lack an immediately following output item. */
export function stripOrphanReasoningItems(items: readonly unknown[]): Record<string, unknown>[] {
  const objects = items.filter((item): item is Record<string, unknown> => isObject(item));
  const kept: Record<string, unknown>[] = [];
  for (let i = 0; i < objects.length; i += 1) {
    const item = objects[i];
    if (!item) continue;
    if (item.type === "reasoning") {
      const next = objects[i + 1];
      if (!next || !isAssistantOutputItem(next)) continue;
    }
    kept.push(item);
  }
  return kept;
}

export function convertResponsesInput(
  message: Message,
  account?: string,
): Record<string, unknown>[] {
  if (message.role === "user") {
    return [
      {
        role: "user",
        content: userContentParts(
          message,
          (text) => ({ type: "input_text", text }),
          responsesMedia,
        ),
      },
    ];
  }
  if (message.role === "assistant") {
    const items = responseItems(message, account);
    if (items && items.length > 0) {
      const cleaned = stripOrphanReasoningItems(items);
      if (cleaned.length > 0) return cleaned;
    }
    const output: Record<string, unknown>[] = [];
    if (message.content.length > 0) {
      output.push({
        type: "message",
        role: "assistant",
        content: [{ type: "output_text", text: message.content }],
      });
    }
    for (const call of message.toolCalls) {
      output.push({
        type: "function_call",
        call_id: call.id,
        name: call.name,
        arguments: JSON.stringify(call.args ?? {}),
      });
    }
    return output;
  }
  return [{ type: "function_call_output", call_id: message.toolCallId, output: message.content }];
}

function reasoningPayload(
  request: ModelRequest,
  runtime: ProviderRuntime,
  model: ReturnType<typeof modelConfig>,
): Record<string, unknown> {
  if (model?.reasoning === false) return {};
  const thinkingMode = model?.compat?.thinking ?? runtime.config.thinking;
  const explicitDisable = thinkingMode === "disabled" || request.reasoning === "none";
  if (explicitDisable) {
    return model?.reasoningLevels?.includes("none") ? { reasoning: { effort: "none" } } : {};
  }
  const requested =
    request.reasoning ?? (thinkingMode === "enabled" ? ("medium" as const) : undefined);
  if (requested !== undefined) {
    const normalized = normalizeEffort(requested, model);
    const effort =
      normalized === "max" && !model?.reasoningLevels?.includes("max") ? "xhigh" : normalized;
    return {
      reasoning: {
        effort,
        summary: "auto",
      },
    };
  }
  return model?.reasoning ? { reasoning: { summary: "auto" } } : {};
}

/** The request-level level stays the first recorded one; later ones are input items. */
function responsesEffort(
  request: ModelRequest,
  runtime: ProviderRuntime,
  model: ReturnType<typeof modelConfig>,
) {
  const payloadOf = (effort: SentEffort) =>
    reasoningPayload(withEffort(request, effort), runtime, model);
  const plan = effortPlan(request, runtime, (effort) => {
    const sent = payloadOf(effort).reasoning;
    if (isObject(sent) && typeof sent.effort === "string") return sent.effort;
    return effort === "auto" ? defaultEffort(apiModel(request)) : undefined;
  });
  const input = request.messages.flatMap((message) => {
    const effort = plan?.updates.get(message);
    const items = convertResponsesInput(message, runtime.account);
    return effort ? [{ type: "configuration_update", reasoning: { effort } }, ...items] : items;
  });
  return {
    reasoning: plan ? payloadOf(plan.base) : reasoningPayload(request, runtime, model),
    input: stripOrphanReasoningItems(input),
  };
}

export function buildResponsesBody(
  request: ModelRequest,
  runtime: ProviderRuntime,
  warn: Warn,
): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  const { reasoning, input } = responsesEffort(request, runtime, model);
  const choice = resolveToolChoice(request, runtime, reasoning);
  const hasTools = request.tools.length > 0;
  const parallel = hasTools ? effectiveParallelTools(runtime, model, request) : undefined;
  const cacheEnabled = promptCacheEnabled(runtime, model) && supportsPromptCacheKey(runtime, model);
  const cacheKey = request.promptCacheKey || runtime.config.promptCacheKey;
  const cacheRetention =
    cacheEnabled && !isOpenRouter(runtime) && promptCacheTtl(runtime, model) === "1h"
      ? "24h"
      : undefined;
  const strictTools = model?.compat?.strictTools ?? runtime.config.strictTools;
  const { orderedTools } = orderToolsForCache(request.tools);
  const format = request.responseFormat ?? structuredOutputFormat(model);
  const text = format
    ? {
        text: {
          format: { type: "json_schema", name: format.name, ...jsonSchemaFormat(format, warn) },
        },
      }
    : {};
  const combinedSystem = [request.system, request.systemDynamic?.trim()]
    .filter((entry): entry is string => typeof entry === "string" && entry.length > 0)
    .join("\n\n");
  const body: Record<string, unknown> = {
    model: apiModel(request),
    instructions: combinedSystem,
    input,
    tools: hasTools
      ? orderedTools.map((tool) => {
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
            name: tool.name,
            description: tool.description,
            parameters,
            ...(strict ? { strict: true } : {}),
          };
        })
      : undefined,
    stream: true,
    store: false,
    ...(model?.reasoning === false ? {} : { include: ["reasoning.encrypted_content"] }),
    max_output_tokens: choice.maxTokens,
    ...text,
    ...(request.temperature === undefined || model?.temperature === false
      ? {}
      : { temperature: request.temperature }),
    ...reasoning,
    ...(parallel === undefined ? {} : { parallel_tool_calls: parallel }),
    ...(cacheEnabled && cacheKey ? { prompt_cache_key: cacheKey } : {}),
    ...(cacheRetention ? { prompt_cache_retention: cacheRetention } : {}),
    ...(choice.toolChoice ? { tool_choice: choice.toolChoice } : {}),
    ...requestExtra(runtime, model, request),
  };
  body.stream = true;
  if (runtime.account) {
    // The ChatGPT backend refuses these.
    delete body.max_output_tokens;
    delete body.temperature;
    delete body.prompt_cache_retention;
  }
  return body;
}
