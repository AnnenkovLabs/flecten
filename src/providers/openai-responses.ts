import { isObject, parseToolArgs } from "../util/json";
import {
  apiModel,
  hasHeader,
  modelConfig,
  promptCacheEnabled,
  requestHeaders,
  supportsPromptCacheKey,
} from "./compat";
import { endpoint, postStream } from "./http";
import { buildResponsesBody, stripOrphanReasoningItems } from "./openai-responses-body";
import { ModelOutputError, toolArgumentObject } from "./output-issue";
import { defaultWarn, type Warn } from "./schema";
import { classifyStreamError, parseSse, recordSseRateLimit, StreamEvents } from "./sse";
import type { StreamFinishReason } from "./stream-recovery";
import type { ModelEvent, ModelProvider, ProviderRuntime } from "./types";

interface ResponsesUsage {
  input_tokens?: number;
  output_tokens?: number;
  input_tokens_details?: { cached_tokens?: number };
  output_tokens_details?: { reasoning_tokens?: number };
}

interface StreamCall {
  itemId: string;
  callId: string;
  index: number;
  kind: "function_call" | "custom_tool_call";
  name: string;
  arguments: string;
  done: boolean;
  emitted: boolean;
}

function isToolCallItem(item: Record<string, unknown>): boolean {
  return item.type === "function_call" || item.type === "custom_tool_call";
}

function toolItemRawArgs(item: Record<string, unknown>): string {
  if (item.type === "custom_tool_call") {
    if (typeof item.input === "string") return item.input;
  }
  return typeof item.arguments === "string" ? item.arguments : "";
}

function readUsage(value: unknown): ModelEvent | undefined {
  if (!isObject(value)) return undefined;
  const usage = value as ResponsesUsage;
  if (typeof usage.input_tokens !== "number" && typeof usage.output_tokens !== "number") {
    return undefined;
  }
  const reasoning = usage.output_tokens_details?.reasoning_tokens;
  return {
    type: "usage",
    input: usage.input_tokens ?? 0,
    output: usage.output_tokens ?? 0,
    cached: usage.input_tokens_details?.cached_tokens ?? 0,
    ...(typeof reasoning === "number" ? { reasoning } : {}),
  };
}

function readReason(response: unknown, hasCalls: boolean): StreamFinishReason {
  if (isObject(response) && isObject(response.incomplete_details)) {
    const reason = response.incomplete_details.reason;
    if (reason === "max_output_tokens") return "max_tokens";
    if (reason === "content_filter") return "content_filter";
  }
  if (hasCalls) return "tool_use";
  return "end";
}

function itemText(item: unknown): string {
  if (!isObject(item) || !Array.isArray(item.content)) return "";
  return item.content
    .map((part) => {
      if (!isObject(part)) return "";
      const text = typeof part.text === "string" ? part.text : "";
      return text;
    })
    .join("");
}

function itemReasoning(item: unknown): string {
  if (!isObject(item)) return "";
  const summary = Array.isArray(item.summary)
    ? item.summary
        .map((part) => (isObject(part) && typeof part.text === "string" ? part.text : ""))
        .join("")
    : "";
  if (summary.length > 0) return summary;
  return itemText(item);
}

export function createOpenAiResponses(
  runtime: ProviderRuntime,
  warn: Warn = defaultWarn,
): ModelProvider {
  return {
    id: "openai-responses",
    model: "",
    async *stream(request, signal, onRateLimit): AsyncGenerator<ModelEvent> {
      const model = modelConfig(runtime, request.model);
      const headers = requestHeaders(runtime, model, request);
      if (runtime.apiKey && !hasHeader(headers, "authorization")) {
        headers.authorization = `Bearer ${runtime.apiKey}`;
      }
      const cacheKey = request.promptCacheKey || runtime.config.promptCacheKey;
      if (
        promptCacheEnabled(runtime, model) &&
        supportsPromptCacheKey(runtime, model) &&
        cacheKey
      ) {
        headers.session_id ??= cacheKey;
        headers.conversation_id ??= cacheKey;
      }
      if (runtime.account && cacheKey) {
        Object.assign(headers, { "session-id": cacheKey, "thread-id": cacheKey });
      }

      const response = await postStream({
        onRateLimit,
        url: endpoint(runtime.baseUrl, "/responses"),
        headers,
        body: buildResponsesBody(request, runtime, warn),
        signal,
        providerId: runtime.providerId,
        model: apiModel(request),
        ...(model?.quotaGroup ? { quotaGroup: model.quotaGroup } : {}),
        ...(runtime.fetch ? { fetch: runtime.fetch } : {}),
        ...(runtime.config.transport?.retries === undefined
          ? {}
          : { retries: runtime.config.transport.retries }),
      });
      if (!response.body)
        throw new ModelOutputError("empty_body", "provider returned an empty body");

      const events = new StreamEvents();
      const calls = new Map<string, StreamCall>();
      const outputItems: unknown[] = [];
      let usage: ModelEvent | undefined;
      let terminal: Record<string, unknown> | undefined;
      let terminalType = "";
      let sawTerminal = false;
      let sawText = false;
      let sawReasoning = false;

      const emitCall = (call: StreamCall): ModelEvent | undefined => {
        if (call.emitted || !call.name) return undefined;
        call.emitted = true;
        return {
          type: "tool_call",
          id: call.callId,
          name: call.name,
          args:
            call.kind === "custom_tool_call"
              ? parseToolArgs(call.arguments, { allowTruncated: false })
              : toolArgumentObject(call.arguments.trim() || "{}"),
        };
      };

      const failStream = (payload: unknown, fallback: string): never => {
        const classified = classifyStreamError(payload, fallback);
        const limit = recordSseRateLimit(
          payload,
          runtime,
          apiModel(request),
          model?.quotaGroup,
          classified.status ?? (classified.kind === "rate_limit" ? 429 : undefined),
        );
        return events.fail(classified.kind, classified.message, {
          providerCode: classified.providerCode,
          status: classified.status,
          retryAfterMs: limit?.retryAfterMs,
          resetAt: limit?.resetAt,
          limitKind: limit?.kind,
        });
      };

      try {
        for await (const message of parseSse(
          response.body,
          signal,
          runtime.config.transport?.idleTimeoutMs,
        )) {
          let event: Record<string, unknown>;
          try {
            const parsed = JSON.parse(message.data) as unknown;
            if (!isObject(parsed)) continue;
            event = parsed;
          } catch {
            continue;
          }

          const type = typeof event.type === "string" ? event.type : message.event;
          if (type === "error" || (type === "" && isObject(event.error))) {
            failStream(event, "provider stream error");
          }

          if (type === "response.output_text.delta" && typeof event.delta === "string") {
            sawText = true;
            yield events.emit({ type: "text", delta: event.delta });
            continue;
          }

          if (
            (type === "response.reasoning_summary_text.delta" ||
              type === "response.reasoning_text.delta") &&
            typeof event.delta === "string"
          ) {
            sawReasoning = true;
            yield events.emit({ type: "reasoning", delta: event.delta });
            continue;
          }

          if (type === "response.output_item.added" && isObject(event.item)) {
            const item = event.item;
            if (isToolCallItem(item)) {
              const itemId = typeof item.id === "string" ? item.id : "";
              const callId = typeof item.call_id === "string" ? item.call_id : itemId;
              const index =
                typeof event.output_index === "number" ? event.output_index : calls.size;
              const key = itemId || callId || `idx_${index}`;
              const name = typeof item.name === "string" ? item.name : "";
              const initial = toolItemRawArgs(item);
              calls.set(key, {
                itemId,
                callId: callId || key,
                index,
                kind: item.type === "custom_tool_call" ? "custom_tool_call" : "function_call",
                name,
                arguments: initial,
                done: false,
                emitted: false,
              });
              if (name) yield events.emit({ type: "tool_call_progress", index, name });
              if (initial) yield events.emit({ type: "tool_call_progress", index, delta: initial });
            }
            continue;
          }

          if (
            type === "response.function_call_arguments.delta" ||
            type === "response.custom_tool_call_input.delta"
          ) {
            const itemId = typeof event.item_id === "string" ? event.item_id : "";
            const call =
              calls.get(itemId) ??
              (typeof event.output_index === "number"
                ? calls.get(`idx_${event.output_index}`)
                : undefined);
            if (call && typeof event.delta === "string") {
              call.arguments += event.delta;
              yield events.emit({
                type: "tool_call_progress",
                index: call.index,
                delta: event.delta,
              });
            }
            continue;
          }

          if (
            type === "response.function_call_arguments.done" ||
            type === "response.custom_tool_call_input.done"
          ) {
            const itemId = typeof event.item_id === "string" ? event.item_id : "";
            const call =
              calls.get(itemId) ??
              (typeof event.output_index === "number"
                ? calls.get(`idx_${event.output_index}`)
                : undefined);
            if (call) {
              const finalized =
                type === "response.custom_tool_call_input.done"
                  ? typeof event.input === "string"
                    ? event.input
                    : undefined
                  : typeof event.arguments === "string"
                    ? event.arguments
                    : undefined;
              if (finalized !== undefined) call.arguments = finalized;
              call.done = true;
              const toolEvent = emitCall(call);
              if (toolEvent) yield events.emit(toolEvent);
            }
            continue;
          }

          if (type === "response.output_item.done" && isObject(event.item)) {
            const item = event.item;
            outputItems.push(item);
            if (isToolCallItem(item)) {
              const itemId = typeof item.id === "string" ? item.id : "";
              const callId = typeof item.call_id === "string" ? item.call_id : itemId;
              const index =
                typeof event.output_index === "number" ? event.output_index : calls.size;
              const key = itemId || callId || `idx_${index}`;
              const rawArgs = toolItemRawArgs(item);
              let call =
                calls.get(key) ??
                (callId ? calls.get(callId) : undefined) ??
                calls.get(`idx_${index}`);
              if (!call) {
                call = {
                  itemId,
                  callId: callId || key,
                  index,
                  kind: item.type === "custom_tool_call" ? "custom_tool_call" : "function_call",
                  name: typeof item.name === "string" ? item.name : "",
                  arguments: rawArgs,
                  done: true,
                  emitted: false,
                };
                calls.set(key, call);
              } else {
                if (rawArgs.length > 0 || !call.arguments) call.arguments = rawArgs;
                if (typeof item.name === "string" && !call.name) call.name = item.name;
                if (callId && !call.callId) call.callId = callId;
                call.done = true;
              }
              const toolEvent = emitCall(call);
              if (toolEvent) yield events.emit(toolEvent);
            } else if (item.type === "message" && !sawText) {
              const text = itemText(item);
              if (text.length > 0) {
                sawText = true;
                yield events.emit({ type: "text", delta: text });
              }
            } else if (item.type === "reasoning" && !sawReasoning) {
              const text = itemReasoning(item);
              if (text.length > 0) {
                sawReasoning = true;
                yield events.emit({ type: "reasoning", delta: text });
              }
            }
            continue;
          }

          if (type === "response.completed" || type === "response.incomplete") {
            terminal = isObject(event.response) ? event.response : {};
            terminalType = type;
            sawTerminal = true;
            break;
          }

          if (type === "response.failed") {
            const failure = isObject(event.response) ? event.response : event;
            const nextUsage = readUsage(failure.usage);
            if (nextUsage) usage = nextUsage;
            failStream(failure, "response failed");
          }
        }
      } catch (error) {
        if (usage) yield events.emit(usage);
        if (signal.aborted) throw error;
        events.interrupted(error, "response.completed");
      }

      if (!sawTerminal) {
        if (usage) yield events.emit(usage);
        events.requireDone("response.completed or response.incomplete");
      }

      if (Array.isArray(terminal?.output)) {
        const seenItemIds = new Set(
          outputItems.flatMap((entry) =>
            isObject(entry) && typeof entry.id === "string" && entry.id.length > 0
              ? [entry.id]
              : [],
          ),
        );
        const hasMessageItem = outputItems.some(
          (entry) => isObject(entry) && entry.type === "message",
        );
        for (const item of terminal.output) {
          if (!isObject(item)) continue;
          const itemId = typeof item.id === "string" ? item.id : "";
          const itemComplete =
            item.status !== "incomplete" &&
            (terminalType === "response.completed" || item.status === "completed");
          if (isToolCallItem(item)) {
            const callId = typeof item.call_id === "string" ? item.call_id : itemId;
            const key = itemId || callId || `idx_${calls.size}`;
            const rawArgs = toolItemRawArgs(item);
            const existing =
              calls.get(key) ??
              (callId ? calls.get(callId) : undefined) ??
              [...calls.values()].find(
                (c) => (callId && c.callId === callId) || (itemId && c.itemId === itemId),
              );
            if (existing) {
              if (!existing.emitted) {
                if (
                  rawArgs.length > 0 &&
                  (!existing.done ||
                    existing.arguments.trim().length === 0 ||
                    rawArgs !== existing.arguments)
                ) {
                  existing.arguments = rawArgs;
                }
                if (typeof item.name === "string" && item.name) existing.name = item.name;
                if (callId) existing.callId = callId;
                if (itemId) existing.itemId = itemId;
                if (itemComplete) existing.done = true;
              }
            } else {
              calls.set(key, {
                itemId,
                callId: callId || key,
                index: calls.size,
                kind: item.type === "custom_tool_call" ? "custom_tool_call" : "function_call",
                name: typeof item.name === "string" ? item.name : "",
                arguments: rawArgs,
                done: itemComplete,
                emitted: false,
              });
            }
          } else if (item.type === "message") {
            if ((itemId && !seenItemIds.has(itemId)) || (!itemId && !hasMessageItem)) {
              outputItems.push(item);
              if (itemId) seenItemIds.add(itemId);
            }
            if (!sawText) {
              const text = itemText(item);
              if (text.length > 0) {
                sawText = true;
                yield events.emit({ type: "text", delta: text });
              }
            }
          } else if (item.type === "reasoning") {
            if (itemId && !seenItemIds.has(itemId) && outputItems.length === 0) {
              outputItems.push(item);
              seenItemIds.add(itemId);
            }
            if (!sawReasoning) {
              const text = itemReasoning(item);
              if (text.length > 0) {
                sawReasoning = true;
                yield events.emit({ type: "reasoning", delta: text });
              }
            }
          }
        }
      }

      const provisionalReason = readReason(terminal, calls.size > 0);
      for (const call of calls.values()) {
        if (provisionalReason === "max_tokens" && !call.done) continue;
        const toolEvent = emitCall(call);
        if (toolEvent) yield events.emit(toolEvent);
      }
      const emittedCalls = [...calls.values()].filter((call) => call.emitted);
      if (outputItems.length > 0) {
        const recordedIds = new Set(
          outputItems.flatMap((item) =>
            isObject(item) && isToolCallItem(item) && typeof item.call_id === "string"
              ? [item.call_id]
              : [],
          ),
        );
        for (const call of emittedCalls) {
          if (recordedIds.has(call.callId)) continue;
          outputItems.push(
            call.kind === "custom_tool_call"
              ? {
                  type: "custom_tool_call",
                  ...(call.itemId ? { id: call.itemId } : {}),
                  call_id: call.callId,
                  name: call.name,
                  input: call.arguments,
                }
              : {
                  type: "function_call",
                  ...(call.itemId ? { id: call.itemId } : {}),
                  call_id: call.callId,
                  name: call.name,
                  arguments: call.arguments.trim().length > 0 ? call.arguments : "{}",
                },
          );
        }
      }
      const nextUsage = readUsage(terminal?.usage);
      if (nextUsage) usage = nextUsage;
      const cleanedItems = stripOrphanReasoningItems(outputItems);
      if (cleanedItems.length > 0) {
        yield events.emit({
          type: "provider_data",
          data: { kind: "openai-responses", items: cleanedItems, account: runtime.account },
        });
      }
      if (usage) yield events.emit(usage);
      yield events.done(readReason(terminal, emittedCalls.length > 0));
    },
  };
}
