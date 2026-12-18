import { userContentParts } from "../core/inline-images";
import type { Message, ToolCall } from "../core/types";
import { isObject } from "../util/json";
import {
  apiModel,
  geminiThinking,
  hasHeader,
  modelConfig,
  requestExtra,
  requestHeaders,
} from "./compat";
import { normalizeBaseUrl, postStream } from "./http";
import { ModelOutputError, toolArgumentObject } from "./output-issue";
import { geminiSchema, structuredOutputFormat } from "./schema";
import { classifyStreamError, parseSse, recordSseRateLimit, StreamEvents } from "./sse";
import type { StreamFinishReason } from "./stream-recovery";
import { orderToolsForCache } from "./tool-order";
import type { ModelEvent, ModelProvider, ModelRequest, ProviderRuntime } from "./types";

interface GeminiPart {
  text?: string;
  inlineData?: { mimeType: string; data: string };
  thought?: boolean;
  thoughtSignature?: string;
  functionCall?: { id?: string; name?: string; args?: unknown };
  functionResponse?: { id?: string; name?: string; response?: unknown };
}

interface GeminiUsage {
  promptTokenCount?: number | undefined;
  candidatesTokenCount?: number | undefined;
  thoughtsTokenCount?: number | undefined;
  cachedContentTokenCount?: number | undefined;
}

interface GeminiChunk {
  candidates?: Array<{
    content?: { parts?: GeminiPart[]; role?: string };
    finishReason?: string;
  }>;
  usageMetadata?: GeminiUsage;
  promptFeedback?: { blockReason?: string };
  error?: { message?: string };
}

function geminiParts(message: Message): GeminiPart[] | undefined {
  if (message.role !== "assistant" || !isObject(message.providerData)) return undefined;
  if (message.providerData.kind !== "gemini") return undefined;
  return Array.isArray(message.providerData.parts)
    ? (message.providerData.parts as GeminiPart[])
    : undefined;
}

function pushUserParts(output: Record<string, unknown>[], parts: GeminiPart[]): void {
  if (parts.length === 0) return;
  const last = output.at(-1);
  if (last?.role === "user" && Array.isArray(last.parts)) {
    last.parts.push(...parts);
    return;
  }
  output.push({ role: "user", parts });
}

function convertMessages(messages: Message[]): Record<string, unknown>[] {
  const output: Record<string, unknown>[] = [];
  let index = 0;

  while (index < messages.length) {
    const message = messages[index];
    if (!message) break;

    if (message.role === "user") {
      pushUserParts(
        output,
        userContentParts<GeminiPart>(
          message,
          (text) => ({ text }),
          (image) => ({
            inlineData: { mimeType: image.mediaType, data: image.data },
          }),
        ),
      );
      index += 1;
      continue;
    }

    if (message.role === "assistant") {
      const raw = geminiParts(message);
      if (raw && raw.length > 0) {
        output.push({ role: "model", parts: raw });
        index += 1;
        continue;
      }
      const parts: GeminiPart[] = [];
      if (message.content.length > 0) parts.push({ text: message.content });
      for (const call of message.toolCalls) {
        parts.push({
          functionCall: {
            ...(call.id && !call.id.startsWith("call_gemini_") ? { id: call.id } : {}),
            name: call.name,
            args: call.args,
          },
          ...(isObject(call.extraContent) && typeof call.extraContent.thoughtSignature === "string"
            ? { thoughtSignature: call.extraContent.thoughtSignature }
            : {}),
        });
      }
      if (parts.length > 0) output.push({ role: "model", parts });
      index += 1;
      continue;
    }

    const parts: GeminiPart[] = [];
    while (index < messages.length && messages[index]?.role === "tool") {
      const toolMessage = messages[index];
      if (toolMessage?.role !== "tool") break;
      parts.push({
        functionResponse: {
          ...(toolMessage.toolCallId && !toolMessage.toolCallId.startsWith("call_gemini_")
            ? { id: toolMessage.toolCallId }
            : {}),
          name: toolMessage.name,
          response: {
            result: toolMessage.content,
            ...(toolMessage.isError ? { error: true } : {}),
          },
        },
      });
      index += 1;
    }
    pushUserParts(output, parts);
  }

  return output;
}

function buildBody(request: ModelRequest, runtime: ProviderRuntime): Record<string, unknown> {
  const model = modelConfig(runtime, request.model);
  const thinking = geminiThinking(
    request.model,
    model,
    request.reasoning,
    runtime.config.thinking,
  ) as {
    thinkingConfig?: Record<string, unknown>;
  };
  const format = request.responseFormat ?? structuredOutputFormat(model);
  const hasTools = request.tools.length > 0;
  const { orderedTools } = orderToolsForCache(request.tools);
  const dynamic = request.systemDynamic?.trim() ?? "";
  const systemParts = [
    ...(request.system.length > 0 ? [{ text: request.system }] : []),
    ...(dynamic.length > 0 ? [{ text: dynamic }] : []),
  ];
  // ponytail: Gemini relies on implicit prefix caching; explicit cachedContents CRUD lifecycle is deferred unless needed.
  const body: Record<string, unknown> = {
    contents: convertMessages(request.messages),
    ...(systemParts.length > 0 ? { systemInstruction: { parts: systemParts } } : {}),
    tools: hasTools
      ? [
          {
            functionDeclarations: orderedTools.map((tool) => ({
              name: tool.name,
              description: tool.description,
              parameters: geminiSchema(tool.parameters),
            })),
          },
        ]
      : undefined,
    generationConfig: {
      maxOutputTokens: request.maxTokens,
      ...(request.temperature === undefined || model?.temperature === false
        ? {}
        : { temperature: request.temperature }),
      ...(thinking.thinkingConfig ? { thinkingConfig: thinking.thinkingConfig } : {}),
      ...(format
        ? {
            responseMimeType: "application/json",
            responseSchema: geminiSchema(format.schema),
          }
        : {}),
    },
    ...(hasTools && request.toolChoice === "required"
      ? { toolConfig: { functionCallingConfig: { mode: "ANY" } } }
      : hasTools && request.toolChoice === "none"
        ? { toolConfig: { functionCallingConfig: { mode: "NONE" } } }
        : hasTools && request.toolChoice === "auto"
          ? { toolConfig: { functionCallingConfig: { mode: "AUTO" } } }
          : {}),
    ...requestExtra(runtime, model, request),
  };
  return body;
}

function streamUrl(baseUrl: string, model: string): string {
  const base = normalizeBaseUrl(baseUrl);
  return `${base}/models/${encodeURIComponent(model)}:streamGenerateContent?alt=sse`;
}

function mergeUsage(total: GeminiUsage, usage: GeminiUsage | undefined): GeminiUsage {
  if (!usage) return total;
  return {
    promptTokenCount: usage.promptTokenCount ?? total.promptTokenCount,
    candidatesTokenCount: usage.candidatesTokenCount ?? total.candidatesTokenCount,
    thoughtsTokenCount: usage.thoughtsTokenCount ?? total.thoughtsTokenCount,
    cachedContentTokenCount: usage.cachedContentTokenCount ?? total.cachedContentTokenCount,
  };
}

function mapFinish(reason: string | undefined, calls: number): StreamFinishReason {
  if (reason === "MAX_TOKENS") return "max_tokens";
  if (reason === "SAFETY") return "safety";
  if (
    reason === "RECITATION" ||
    reason === "BLOCKLIST" ||
    reason === "PROHIBITED_CONTENT" ||
    reason === "SPII"
  ) {
    return "content_filter";
  }
  if (calls > 0) return "tool_use";
  return "end";
}

function appendPart(parts: GeminiPart[], part: GeminiPart): void {
  const last = parts.at(-1);
  if (part.functionCall) {
    parts.push({
      functionCall: part.functionCall,
      ...(part.thoughtSignature ? { thoughtSignature: part.thoughtSignature } : {}),
    });
    return;
  }
  if (part.text !== undefined && part.text.length > 0) {
    if (
      last &&
      last.text !== undefined &&
      !last.functionCall &&
      (last.thought ?? false) === (part.thought ?? false)
    ) {
      last.text += part.text;
      if (part.thoughtSignature) last.thoughtSignature = part.thoughtSignature;
    } else {
      parts.push({ ...part });
    }
    return;
  }
  if (part.thoughtSignature) {
    if (
      last &&
      !last.functionCall &&
      (!last.thoughtSignature ||
        part.thought === undefined ||
        (last.thought ?? false) === part.thought)
    ) {
      last.thoughtSignature = part.thoughtSignature;
    } else {
      parts.push({
        ...(part.thought !== undefined ? { thought: part.thought } : {}),
        text: part.text ?? "",
        thoughtSignature: part.thoughtSignature,
      });
    }
  }
}

export function createGemini(runtime: ProviderRuntime): ModelProvider {
  return {
    id: "gemini",
    model: "",
    async *stream(request, signal, onRateLimit): AsyncGenerator<ModelEvent> {
      const model = modelConfig(runtime, request.model);
      const headers: Record<string, string> = {
        "content-type": "application/json",
        ...requestHeaders(runtime, model, request),
      };
      if (runtime.apiKey && !hasHeader(headers, "x-goog-api-key"))
        headers["x-goog-api-key"] = runtime.apiKey;

      const response = await postStream({
        onRateLimit,
        url: streamUrl(runtime.baseUrl, apiModel(request)),
        headers,
        body: buildBody(request, runtime),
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
      const parts: GeminiPart[] = [];
      const calls: ToolCall[] = [];
      let usage: GeminiUsage = {};
      let finish: string | undefined;
      let callIndex = 0;

      try {
        for await (const message of parseSse(
          response.body,
          signal,
          runtime.config.transport?.idleTimeoutMs,
        )) {
          let chunk: GeminiChunk;
          try {
            chunk = JSON.parse(message.data) as GeminiChunk;
          } catch {
            continue;
          }
          if (chunk.error) {
            const classified = classifyStreamError(chunk, "provider stream error");
            const limit = recordSseRateLimit(
              chunk,
              runtime,
              apiModel(request),
              model?.quotaGroup,
              classified.status ?? (classified.kind === "rate_limit" ? 429 : undefined),
            );
            events.fail(classified.kind, classified.message, {
              providerCode: classified.providerCode,
              status: classified.status,
              retryAfterMs: limit?.retryAfterMs,
              resetAt: limit?.resetAt,
              limitKind: limit?.kind,
            });
          }
          if (chunk.promptFeedback?.blockReason) {
            events.fail(
              "safety",
              `Gemini blocked the request: ${chunk.promptFeedback.blockReason}`,
              { providerCode: "content_policy_violation" },
            );
          }
          usage = mergeUsage(usage, chunk.usageMetadata);

          for (const candidate of chunk.candidates ?? []) {
            if (candidate.finishReason) finish = candidate.finishReason;
            for (const part of candidate.content?.parts ?? []) {
              appendPart(parts, part);
              if (part.text && part.thought) {
                yield events.emit({ type: "reasoning", delta: part.text });
              } else if (part.text) {
                yield events.emit({ type: "text", delta: part.text });
              }
              if (part.functionCall?.name) {
                const name = part.functionCall.name;
                const args = toolArgumentObject(part.functionCall.args ?? {});
                part.functionCall.args = args;
                const id =
                  typeof part.functionCall.id === "string" && part.functionCall.id.length > 0
                    ? part.functionCall.id
                    : `call_gemini_${callIndex}_${Date.now()}`;
                callIndex += 1;
                const call: ToolCall = {
                  id,
                  name,
                  args,
                  ...(part.thoughtSignature === undefined
                    ? {}
                    : { extraContent: { thoughtSignature: part.thoughtSignature } }),
                };
                calls.push(call);
                yield events.emit({ type: "tool_call_progress", index: callIndex - 1, name });
              }
            }
          }
        }
      } catch (error) {
        const input = usage.promptTokenCount ?? 0;
        const output = (usage.candidatesTokenCount ?? 0) + (usage.thoughtsTokenCount ?? 0);
        const cached = usage.cachedContentTokenCount ?? 0;
        if (input > 0 || output > 0) {
          yield events.emit({
            type: "usage",
            input,
            output,
            cached,
            ...(usage.thoughtsTokenCount === undefined
              ? {}
              : { reasoning: usage.thoughtsTokenCount }),
          });
        }
        if (signal.aborted) throw error;
        events.interrupted(error, "finishReason");
      }

      if (finish === undefined) {
        const input = usage.promptTokenCount ?? 0;
        const output = (usage.candidatesTokenCount ?? 0) + (usage.thoughtsTokenCount ?? 0);
        const cached = usage.cachedContentTokenCount ?? 0;
        if (input > 0 || output > 0) {
          yield events.emit({
            type: "usage",
            input,
            output,
            cached,
            ...(usage.thoughtsTokenCount === undefined
              ? {}
              : { reasoning: usage.thoughtsTokenCount }),
          });
        }
        events.requireDone("finishReason");
      }

      for (const call of calls) {
        yield events.emit({
          type: "tool_call",
          id: call.id,
          name: call.name,
          args: call.args,
          ...(call.extraContent === undefined ? {} : { extraContent: call.extraContent }),
        });
      }

      if (parts.length > 0) {
        yield events.emit({ type: "provider_data", data: { kind: "gemini", parts } });
      }
      const input = usage.promptTokenCount ?? 0;
      const output = (usage.candidatesTokenCount ?? 0) + (usage.thoughtsTokenCount ?? 0);
      const cached = usage.cachedContentTokenCount ?? 0;
      if (input > 0 || output > 0) {
        yield events.emit({
          type: "usage",
          input,
          output,
          cached,
          ...(usage.thoughtsTokenCount === undefined
            ? {}
            : { reasoning: usage.thoughtsTokenCount }),
        });
      }
      if (finish === "MALFORMED_FUNCTION_CALL" || finish === "UNEXPECTED_TOOL_CALL") {
        throw new ModelOutputError(
          finish === "MALFORMED_FUNCTION_CALL" ? "incomplete_tool_arguments" : "unknown_tool_call",
          `Gemini stopped with ${finish}`,
        );
      }
      yield events.done(mapFinish(finish, calls.length));
    },
  };
}
