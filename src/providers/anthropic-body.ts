import { userContentParts } from "../core/inline-images";
import type { Message } from "../core/types";
import type { SentEffort } from "../core/types/reasoning";
import { isObject } from "../util/json";
import { anthropicTools } from "./anthropic-deferred";
import { thinkingRefused } from "./anthropic-thinking";
import { claudeStrictSchema } from "./claude-strict-schema";
import {
  anthropicBudgetFor,
  apiModel,
  isAdaptiveAnthropic,
  isMandatoryMiniMaxThinking,
  isMiniMaxAnthropic,
  mapAnthropicEffort,
  modelConfig,
  promptCacheEnabled,
  promptCacheTtl,
  requestExtra,
} from "./compat";
import { defaultEffort, type EffortPlan, effortPlan, withEffort } from "./effort-cache";
import { documentedClaude, resolveToolChoice } from "./forced-tools";
import { anthropicMedia } from "./input-media";
import { anthropicSchema, strictSchema, structuredOutputFormat } from "./schema";
import { orderToolsForCache } from "./tool-order";
import type { ModelRequest, ProviderRuntime } from "./types";

function pushUserBlocks(
  output: Record<string, unknown>[],
  ephemeralFlags: boolean[],
  blocks: Record<string, unknown>[],
  ephemeral: boolean,
): void {
  const last = output.at(-1);
  const lastEphemeral = ephemeralFlags.at(-1) ?? false;
  if (!ephemeral && !lastEphemeral && last?.role === "user" && Array.isArray(last.content)) {
    last.content.push(...blocks);
    return;
  }
  output.push({ role: "user", content: blocks });
  ephemeralFlags.push(ephemeral);
}

function anthropicBlocks(message: Message): unknown[] | undefined {
  if (message.role !== "assistant" || !isObject(message.providerData)) return undefined;
  if (message.providerData.kind !== "anthropic") return undefined;
  return Array.isArray(message.providerData.blocks) ? message.providerData.blocks : undefined;
}

function cacheControl(ttl: "5m" | "1h"): Record<string, unknown> {
  return ttl === "1h" ? { type: "ephemeral", ttl: "1h" } : { type: "ephemeral" };
}

export function convertAnthropicMessages(
  messages: Message[],
  caching = false,
  ttl: "5m" | "1h" = "5m",
  updates?: EffortPlan["updates"],
  references?: ReadonlySet<string>,
): Record<string, unknown>[] {
  const output: Record<string, unknown>[] = [];
  const ephemeralFlags: boolean[] = [];
  let index = 0;

  while (index < messages.length) {
    const message = messages[index];
    if (!message) break;

    if (message.role === "user") {
      const userBlocks = userContentParts(
        message,
        (text) => ({ type: "text", text }),
        anthropicMedia,
      );
      const effort = updates?.get(message);
      if (effort) {
        output.push({ role: "system", content: [], output_config: { effort } });
        ephemeralFlags.push(false);
      }
      pushUserBlocks(output, ephemeralFlags, userBlocks, message.ephemeral === true);
      index += 1;
      continue;
    }

    if (message.role === "assistant") {
      const raw = anthropicBlocks(message);
      if (raw && raw.length > 0) {
        const filtered = raw
          .filter(
            (entry) =>
              !(
                isObject(entry) &&
                entry.type === "thinking" &&
                (typeof entry.signature !== "string" || entry.signature.length === 0)
              ) && !thinkingRefused(entry),
          )
          .map((entry) => (isObject(entry) ? { ...entry } : entry));
        if (filtered.length > 0) {
          output.push({ role: "assistant", content: filtered });
          ephemeralFlags.push(false);
          index += 1;
          continue;
        }
      }
      const content: Record<string, unknown>[] = [];
      if (message.content.trim().length > 0) {
        content.push({ type: "text", text: message.content });
      }
      for (const call of message.toolCalls) {
        content.push({
          type: "tool_use",
          id: call.id,
          name: call.name,
          input: isObject(call.args) ? call.args : {},
        });
      }
      if (content.length > 0) {
        output.push({ role: "assistant", content });
        ephemeralFlags.push(false);
      }
      index += 1;
      continue;
    }

    const results: Record<string, unknown>[] = [];
    // Text cannot sit beside references inside a result, so it follows all the results.
    const notes: Record<string, unknown>[] = [];
    while (index < messages.length && messages[index]?.role === "tool") {
      const toolMessage = messages[index];
      if (toolMessage?.role !== "tool") break;
      const loaded = toolMessage.loadedTools?.filter((name) => references?.has(name)) ?? [];
      results.push({
        type: "tool_result",
        tool_use_id: toolMessage.toolCallId,
        content: loaded.length
          ? loaded.map((name) => ({ type: "tool_reference", tool_name: name }))
          : toolMessage.content,
        // An error result may hold text only; the note says what went wrong.
        ...(toolMessage.isError && !loaded.length ? { is_error: true } : {}),
      });
      if (loaded.length && toolMessage.loadNote)
        notes.push({ type: "text", text: toolMessage.loadNote });
      index += 1;
    }
    if (results.length > 0) pushUserBlocks(output, ephemeralFlags, [...results, ...notes], false);
  }

  if (caching) {
    const lastNonEphemeralIdx = ephemeralFlags.lastIndexOf(false);
    let remainingBreakpoints = 2;
    for (let msgIdx = lastNonEphemeralIdx; msgIdx >= 0 && remainingBreakpoints > 0; msgIdx -= 1) {
      if (ephemeralFlags[msgIdx]) continue;
      const item = output[msgIdx];
      if (msgIdx < lastNonEphemeralIdx && item?.role !== "user") continue;
      const blocks = Array.isArray(item?.content) ? item.content : undefined;
      for (let at = (blocks?.length ?? 0) - 1; blocks && at >= 0; at -= 1) {
        const block = blocks[at];
        if (!isObject(block)) continue;
        if (block.type === "thinking" || block.type === "redacted_thinking") continue;
        if (block.type === "text" && typeof block.text === "string" && block.text.length === 0) {
          continue;
        }
        blocks[at] = { ...block, cache_control: cacheControl(ttl) };
        remainingBreakpoints -= 1;
        break;
      }
    }
  }

  return output;
}

export function anthropicThinkingConfig(
  request: ModelRequest,
  runtime: ProviderRuntime,
): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  if (model?.reasoning === false) return {};
  const thinkingMode = model?.compat?.thinking ?? runtime.config.thinking;
  const explicitDisable = thinkingMode === "disabled" || request.reasoning === "none";
  const effort = explicitDisable
    ? undefined
    : (request.reasoning ?? (thinkingMode === "enabled" ? ("medium" as const) : undefined));
  const minimax = isMiniMaxAnthropic(request.model);

  if (explicitDisable) {
    // MiniMax M2/M4 and M3.1 always think and reject thinking.type: "disabled".
    if (isMandatoryMiniMaxThinking(request.model)) return {};
    const off = model?.compat?.thinkingOff ?? documentedClaude(request, model)?.thinkingOff;
    // A model that always thinks gets its lowest effort instead.
    if (off === "unavailable") return { output_config: { effort: "low" } };
    return { thinking: { type: off ?? "disabled" } };
  }
  if (!effort) return {};
  if (!isAdaptiveAnthropic(request.model, model)) {
    const budget = anthropicBudgetFor(effort, request.maxTokens, model?.reasoningBudget);
    if (budget < 1024) return {};
    const opus45 =
      request.model.toLowerCase().includes("opus-4-5") ||
      request.model.toLowerCase().includes("opus-4.5");
    return {
      thinking: { type: "enabled", budget_tokens: budget },
      ...(opus45 ? { output_config: { effort: mapAnthropicEffort(effort, model) } } : {}),
      beta: "interleaved-thinking-2025-05-14",
    };
  }
  if (minimax) {
    const hasCustomLevels = Boolean(model?.reasoningLevels && model.reasoningLevels.length > 0);
    const sendsEffort = hasCustomLevels || isMandatoryMiniMaxThinking(request.model);
    return {
      thinking: { type: "adaptive" },
      ...(sendsEffort ? { output_config: { effort: mapAnthropicEffort(effort, model) } } : {}),
    };
  }
  return {
    thinking: { type: "adaptive", display: "summarized" },
    output_config: { effort: mapAnthropicEffort(effort, model) },
  };
}

/** The request-level fields stay those of the first recorded level; later ones are messages. */
function anthropicEffort(request: ModelRequest, runtime: ProviderRuntime) {
  const configOf = (effort: SentEffort) =>
    anthropicThinkingConfig(withEffort(request, effort), runtime);
  const off = (config: Record<string, unknown>) =>
    isObject(config.thinking) && config.thinking.type !== "adaptive";
  const current = anthropicThinkingConfig(request, runtime);
  // The API rejects a level change while thinking is off.
  const plan = off(current)
    ? undefined
    : effortPlan(request, runtime, (effort) => {
        const config = configOf(effort);
        if (off(config)) return undefined;
        const sent = isObject(config.output_config) ? config.output_config.effort : undefined;
        if (typeof sent === "string") return sent;
        return effort === "auto" ? defaultEffort(apiModel(request)) : undefined;
      });
  return { thinking: plan ? configOf(plan.base) : current, updates: plan?.updates };
}

export function buildAnthropicBody(
  request: ModelRequest,
  runtime: ProviderRuntime,
): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  const { thinking, updates } = anthropicEffort(request, runtime);
  const caching = promptCacheEnabled(runtime, model);
  const ttl = promptCacheTtl(runtime, model);
  const strictTools = model?.compat?.strictTools ?? runtime.config.strictTools;
  const documented = documentedClaude(request, model);
  const choice = resolveToolChoice(request, runtime, thinking);
  const unforced = request.toolChoice === "required" && choice.toolChoice === "auto";
  // Without a forced call, strict input is the remaining schema guarantee.
  const strictFallback =
    model?.compat?.strictTools ?? (runtime.config.strictTools || documented?.strictTools);
  const sent = anthropicTools(request, runtime.baseUrl, model);
  const hasTools = sent.tools.length > 0;
  const { orderedTools, cacheToolIndex } = orderToolsForCache(sent.tools);
  const tools = hasTools
    ? orderedTools.map((tool, index) => {
        // Waiting tools stay out of the strict grammar, which caps how many tools it covers.
        const strictly = !tool.deferLoading;
        const strict =
          strictly && strictTools && !unforced ? strictSchema(tool.parameters) : undefined;
        const schema = strict?.strict
          ? strict.schema
          : strictly && unforced && strictFallback
            ? claudeStrictSchema(tool.parameters)
            : undefined;
        return {
          name: tool.name,
          description: tool.description,
          input_schema: schema ?? anthropicSchema(tool.parameters),
          ...(schema ? { strict: true } : {}),
          ...(tool.deferLoading ? { defer_loading: true } : {}),
          // The API rejects a breakpoint on a deferred tool.
          ...(caching && index === cacheToolIndex && !tool.deferLoading
            ? { cache_control: cacheControl(ttl) }
            : {}),
        };
      })
    : undefined;
  const format = request.responseFormat ?? structuredOutputFormat(model);
  const transformed = format?.strict ? strictSchema(format.schema) : undefined;
  const formatSchema = format
    ? transformed?.strict
      ? transformed.schema
      : anthropicSchema(format.schema)
    : undefined;
  const outputConfig = {
    ...(isObject(thinking.output_config) ? thinking.output_config : {}),
    ...(format && formatSchema ? { format: { type: "json_schema", schema: formatSchema } } : {}),
  };

  const thinkingActive = isObject(thinking.thinking) && thinking.thinking.type !== "disabled";
  const dynamic = request.systemDynamic?.trim() ?? "";
  const combinedSystem =
    dynamic.length > 0
      ? request.system.length > 0
        ? `${request.system}\n\n${dynamic}`
        : dynamic
      : request.system;
  const systemBlocks =
    request.system.length > 0 || dynamic.length > 0
      ? caching
        ? [
            ...(request.system.length > 0
              ? [{ type: "text", text: request.system, cache_control: cacheControl(ttl) }]
              : []),
            ...(dynamic.length > 0 ? [{ type: "text", text: dynamic }] : []),
          ]
        : combinedSystem
      : undefined;
  const body: Record<string, unknown> = {
    model: apiModel(request),
    max_tokens: choice.maxTokens,
    ...(systemBlocks !== undefined ? { system: systemBlocks } : {}),
    messages: convertAnthropicMessages(request.messages, caching, ttl, updates, sent.references),
    tools,
    stream: true,
    ...(request.temperature === undefined || thinkingActive || model?.temperature === false
      ? {}
      : { temperature: request.temperature }),
    ...(thinking.thinking ? { thinking: thinking.thinking } : {}),
    ...(Object.keys(outputConfig).length > 0 ? { output_config: outputConfig } : {}),
    ...(choice.toolChoice
      ? { tool_choice: { type: choice.toolChoice === "required" ? "any" : choice.toolChoice } }
      : {}),
    ...requestExtra(runtime, model, request),
  };
  body.stream = true;
  return body;
}
