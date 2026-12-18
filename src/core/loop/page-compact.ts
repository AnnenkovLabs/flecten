import { z } from "zod";
import inContextSummaryPrompt from "../../../prompts/in-context-summary.md" with { type: "text" };
import summaryToolRejection from "../../../prompts/loop/summary-tool-rejection.md" with {
  type: "text",
};
import { pageStartIndex } from "../../context";
import { splitSystemParts } from "../../context/prompt-budget";
import { responseOfError } from "../../providers/response";
import { isObject } from "../../util/json";
import { markdownCode } from "../../util/markdown";
import { parsePageCommand } from "../pages/control";
import { PageRuntime } from "../pages/runtime";
import {
  type PageSummary,
  PageSummaryResponseSchema,
  parsePageSummary,
  stripJsonFence,
} from "../pages/summary";
import { type PageMemoryCheckpoint, summaryOutputTokens } from "../pages/writer";
import type { Message, ToolCall, ToolResult } from "../types";
import { compactContextIfNeeded, contextEstimate } from "./context";
import { toContextMessages } from "./context-messages";
import { resetStablePrefix } from "./prefix-guard";
import type { LoopOptions } from "./types";
import { visionMessages } from "./vision";

const SummarizeTriggerSchema = z.object({
  kind: z.literal("context_page_summarize"),
  focus: z.string().optional(),
  title: z.string().optional(),
});

interface SummarizeTrigger {
  call: ToolCall;
  focus?: string | undefined;
  title?: string | undefined;
}

function findSummarizeTrigger(
  toolCalls: readonly ToolCall[],
  results: readonly ToolResult[],
): SummarizeTrigger | undefined {
  for (let i = 0; i < toolCalls.length; i += 1) {
    const call = toolCalls[i];
    const result = results[i];
    if (!call || !result?.ok) continue;
    const parsed = SummarizeTriggerSchema.safeParse(result.data);
    if (parsed.success) {
      return {
        call,
        ...(parsed.data.focus ? { focus: parsed.data.focus } : {}),
        ...(parsed.data.title ? { title: parsed.data.title } : {}),
      };
    }
  }
  return undefined;
}

function stripProviderDataToolCall(
  providerData: unknown,
  callId: string,
  callIndex: number,
): unknown {
  if (!isObject(providerData)) return providerData;
  if (providerData.kind === "anthropic" && Array.isArray(providerData.blocks)) {
    let removed = false;
    const blocks = providerData.blocks.filter((entry) => {
      if (isObject(entry) && entry.type === "tool_use" && entry.id === callId) {
        removed = true;
        return false;
      }
      return true;
    });
    return removed && blocks.length > 0 ? { ...providerData, blocks } : undefined;
  }
  if (providerData.kind === "openai-responses" && Array.isArray(providerData.items)) {
    let removed = false;
    const items = providerData.items.filter((entry) => {
      if (
        isObject(entry) &&
        entry.type === "function_call" &&
        (entry.call_id === callId || entry.id === callId)
      ) {
        removed = true;
        return false;
      }
      return true;
    });
    return removed && items.length > 0 ? { ...providerData, items } : undefined;
  }
  if (providerData.kind === "gemini" && Array.isArray(providerData.parts)) {
    let removed = false;
    let fnIdx = 0;
    const parts = providerData.parts.filter((entry) => {
      if (isObject(entry) && isObject(entry.functionCall)) {
        const currentIdx = fnIdx;
        fnIdx += 1;
        const entryId = entry.functionCall.id;
        if (entryId === callId || (entryId === undefined && currentIdx === callIndex)) {
          removed = true;
          return false;
        }
      }
      return true;
    });
    return removed && parts.length > 0 ? { ...providerData, parts } : undefined;
  }
  return providerData.kind === "openrouter" ? providerData : undefined;
}

/**
 * Removes the compaction tool call (and its tool result) from the model-visible message history
 * so the model writes the summary directly on the warm prefix without seeing the trigger call.
 */
export function stripCompactionToolCall(messages: Message[], callId: string): void {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i];
    if (message?.role === "tool" && message.toolCallId === callId) {
      messages.splice(i, 1);
      break;
    }
  }
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i];
    if (message?.role !== "assistant") continue;
    const callIndex = message.toolCalls.findIndex((call) => call.id === callId);
    if (callIndex < 0) continue;
    const remaining = message.toolCalls.filter((call) => call.id !== callId);
    if (remaining.length === 0) {
      messages.splice(i, 1);
    } else {
      const { providerData: rawProviderData, ...rest } = message;
      const nextProviderData =
        rawProviderData === undefined
          ? undefined
          : stripProviderDataToolCall(rawProviderData, callId, callIndex);
      messages[i] = {
        ...rest,
        toolCalls: remaining,
        ...(nextProviderData === undefined ? {} : { providerData: nextProviderData }),
      };
    }
    break;
  }
}

export type WarmSummaryOptions = Pick<
  LoopOptions,
  "provider" | "system" | "systemParts" | "tools" | "signal" | "emit" | "language"
> &
  Partial<Pick<LoopOptions, "maxTokens" | "contextWindow" | "reasoning" | "variant">> & {
    toolContext: Pick<LoopOptions["toolContext"], "inspectImage" | "sessionId">;
  };

function isAnthropicProvider(providerId: string, messages: readonly Message[]): boolean {
  if (providerId === "anthropic" || providerId === "anthropic-messages") return true;
  return messages.some(
    (msg) =>
      msg.role === "assistant" &&
      isObject(msg.providerData) &&
      msg.providerData.kind === "anthropic",
  );
}

async function generateInContextSummary(
  messages: Message[],
  options: WarmSummaryOptions,
  focus: string | undefined,
  checkpoint: PageMemoryCheckpoint | undefined,
): Promise<PageSummary | undefined> {
  const focusText = focus && options.language ? await options.language.input(focus) : focus;
  const focusLine = focusText ? `\n\nFocus the summary on: ${focusText}` : "";
  const responseSchema = checkpoint
    ? PageSummaryResponseSchema.extend({
        memoryCandidates: z.array(checkpoint.schema).max(3).optional(),
      })
    : PageSummaryResponseSchema;
  const memoryInstructions = checkpoint ? `\n\n${checkpoint.instructions}` : "";
  const jsonSchema = z.toJSONSchema(responseSchema) as Record<string, unknown>;
  const instruction = `${inContextSummaryPrompt.trim()}\n\n# Response schema\n\n${markdownCode(JSON.stringify(jsonSchema, null, 2), "json")}${focusLine}${memoryInstructions}`;

  const summaryMessages: Message[] = [
    ...messages,
    { role: "user", content: instruction, synthetic: true, ephemeral: true },
  ];
  const isAnthropic = isAnthropicProvider(options.provider.id, messages);
  const modelMessages = await visionMessages(
    summaryMessages,
    options.toolContext.inspectImage,
    options.signal,
  );
  const splitSystem = splitSystemParts(options.system, options.systemParts);
  const sessionId = options.toolContext.sessionId;
  const outputTokens = summaryOutputTokens(
    options.maxTokens,
    options.reasoning,
    options.contextWindow === undefined
      ? undefined
      : options.contextWindow - contextEstimate(options.system, modelMessages, options.tools),
  );

  let text = "";
  let reasoning = "";
  let toolCalls: ToolCall[] = [];
  let providerData: unknown;
  let usageReported = false;
  let responseReported = false;
  let missingReported = false;
  const receipts = new Set<string>();
  let route: { provider?: string; model: string } = { model: options.provider.model };

  const recordResponse = (response: import("../../providers/response").ProviderResponse) => {
    const key = response.attemptId ?? response.requestId ?? "unidentified";
    if (receipts.has(key)) return;
    receipts.add(key);
    responseReported = true;
    options.emit({ type: "provider.response", response });
    if (response.usage === "missing" && response.requested !== false) {
      const provider = response.provider ?? route.provider;
      options.emit({
        type: "usage.unavailable",
        purpose: "compaction",
        ...(provider ? { provider } : {}),
        model: response.model ?? route.model,
      });
      missingReported = true;
    }
  };

  const runStream = async (useStructured: boolean, streamMessages: Message[]): Promise<void> => {
    text = "";
    reasoning = "";
    toolCalls = [];
    providerData = undefined;
    for await (const event of options.provider.stream(
      {
        model: options.provider.model,
        system: splitSystem.staticText,
        ...(splitSystem.dynamicText.length > 0 ? { systemDynamic: splitSystem.dynamicText } : {}),
        messages: streamMessages,
        // Keep identical tool schemas; on Anthropic omit toolChoice and responseFormat
        // so headers, tool_choice, and output_config match normal turns for full cache hits.
        tools: options.tools.specs(),
        ...(!isAnthropic ? { toolChoice: "none" as const } : {}),
        maxTokens: outputTokens,
        ...(useStructured && !isAnthropic
          ? { responseFormat: { name: "page_summary", schema: jsonSchema, strict: false } }
          : {}),
        ...(options.reasoning ? { reasoning: options.reasoning } : {}),
        ...(options.variant ? { variant: options.variant } : {}),
        ...(sessionId ? { promptCacheKey: `flecten:${sessionId}` } : {}),
      },
      options.signal,
    )) {
      if (event.type === "text") text += event.delta;
      else if (event.type === "reasoning") reasoning += event.delta;
      else if (event.type === "tool_call")
        toolCalls.push({ id: event.id, name: event.name, args: event.args });
      else if (event.type === "provider_data") providerData = event.data;
      else if (event.type === "usage") {
        usageReported = true;
        options.emit({
          type: "usage",
          usage: {
            input: event.input,
            output: event.output,
            cached: event.cached,
            ...(event.reasoning === undefined ? {} : { reasoning: event.reasoning }),
            ...(event.cacheWrite === undefined ? {} : { cacheWrite: event.cacheWrite }),
          },
          purpose: "compaction",
          ...(event.provider
            ? { provider: event.provider }
            : route.provider
              ? { provider: route.provider }
              : {}),
          model: event.model ?? route.model,
        });
      } else if (event.type === "route") route = { provider: event.provider, model: event.model };
      else if (event.type === "response") recordResponse(event.response);
      else if (event.type === "done" && event.response) recordResponse(event.response);
    }
  };

  try {
    let usedStructured = !isAnthropic;
    try {
      await runStream(usedStructured, modelMessages);
    } catch (error) {
      if (options.signal.aborted || isAnthropic) throw error;
      const status = isObject(error) ? error.status : undefined;
      if (status !== 400 && status !== 422) throw error;
      usedStructured = false;
      await runStream(false, modelMessages);
    }
    if (text.trim().length === 0 && toolCalls.length > 0 && !options.signal.aborted) {
      // Append the rejected tool turn to keep the cached tools+system+messages prefix intact.
      const toolError = summaryToolRejection.trim();
      await runStream(usedStructured, [
        ...modelMessages,
        {
          role: "assistant",
          content: text,
          reasoning,
          toolCalls,
          ...(providerData === undefined ? {} : { providerData }),
        },
        ...toolCalls.map(
          (call): Message => ({
            role: "tool",
            toolCallId: call.id,
            name: call.name,
            content: toolError,
            isError: true,
          }),
        ),
      ]);
    }
  } catch (error) {
    if (options.signal.aborted) throw error;
    const response = responseOfError(error);
    if (response && !responseReported) recordResponse(response);
    options.emit({
      type: "context.summary.failed",
      stage: "provider",
      reason: response?.outcome ?? (error instanceof Error ? error.name : "unknown_error"),
    });
    return undefined;
  } finally {
    if (!usageReported && !missingReported && !responseReported)
      options.emit({ type: "usage.unavailable", purpose: "compaction", ...route });
  }

  const failSchema = (reason: string): undefined => {
    options.emit({ type: "context.summary.failed", stage: "schema", reason });
    return undefined;
  };
  if (!checkpoint) return parsePageSummary(text) ?? failSchema("summary_schema_invalid");

  let parsed: unknown;
  try {
    parsed = JSON.parse(stripJsonFence(text));
  } catch {
    return failSchema("summary_json_invalid");
  }
  if (!isObject(parsed)) return failSchema("summary_schema_invalid");
  const { memoryCandidates, ...fields } = parsed;
  const summary = parsePageSummary(JSON.stringify(fields));
  if (!summary) return failSchema("summary_schema_invalid");
  if (memoryCandidates !== undefined) {
    try {
      const candidates = z.array(checkpoint.schema).max(3).parse(memoryCandidates);
      if (candidates.length > 0) await checkpoint.capture(candidates, toContextMessages(messages));
    } catch (error) {
      checkpoint.failed(error);
    }
  }
  return summary;
}

/**
 * Handles a tool-triggered compaction request: strips the trigger tool call from the model's
 * visible history, injects summary instructions on the warm context, and commits the compacted page.
 */
export async function runInContextCompaction(
  messages: Message[],
  toolCalls: readonly ToolCall[],
  results: readonly ToolResult[],
  options: LoopOptions,
  pages: PageRuntime,
): Promise<boolean> {
  const trigger = findSummarizeTrigger(toolCalls, results);
  if (!trigger) return false;

  stripCompactionToolCall(messages, trigger.call.id);

  const summary = await generateInContextSummary(
    messages,
    options,
    trigger.focus,
    options.pageWriter?.memoryCheckpoint,
  );
  // If warm summary failed, fall back directly to deterministic summary instead of a cold LLM call.
  const { pageWriter: _pw, ...withoutWriter } = options;
  const compacted = await compactContextIfNeeded(messages, {
    ...(summary ? options : withoutWriter),
    takeCompactionRequest: () => ({
      reason: "page_checkpoint",
      ...(trigger.focus ? { focus: trigger.focus } : {}),
      ...(summary ? { precomputedSummary: summary } : {}),
    }),
  });
  if (!compacted.compacted)
    throw new Error(`Logical page checkpoint failed: ${compacted.reason ?? "no checkpoint"}`);
  pages.checkpointed();
  return true;
}

/** Tries warm in-context summarization using the cached prompt prefix and tools. */
export async function tryWarmCompactionSummary(
  messages: Message[],
  options: WarmSummaryOptions,
  focus: string | undefined,
  checkpoint: PageMemoryCheckpoint | undefined,
): Promise<PageSummary | undefined> {
  return generateInContextSummary(messages, options, focus, checkpoint);
}

const RewindTriggerSchema = z.object({
  kind: z.literal("context_page_rewind"),
  summary: z.string(),
  next: z.string(),
  focus: z.string().optional(),
});

function findBeginPair(
  messages: readonly Message[],
  start: number,
): [Message, Message] | undefined {
  const beginCalls = new Map<string, ToolCall>();
  for (let i = start + 1; i < messages.length; i += 1) {
    const msg = messages[i];
    if (msg?.role === "assistant") {
      for (const call of msg.toolCalls) {
        if (call.name !== "context") continue;
        const parsed = parsePageCommand(call.args);
        if (parsed.success && parsed.data.op === "begin") beginCalls.set(call.id, call);
      }
    } else if (msg?.role === "tool" && msg.name === "context" && !msg.isError) {
      const call = beginCalls.get(msg.toolCallId);
      if (call) {
        return [{ role: "assistant", content: "", reasoning: "", toolCalls: [call] }, { ...msg }];
      }
    }
  }
  return undefined;
}

/** Shared rewind mutation used by both live loop execution and durable event replay. */
export function applyContextRewind(
  messages: Message[],
  rewind: { readonly summary: string; readonly next: string; readonly focus?: string | undefined },
  hadActivePage = new PageRuntime(messages).active() !== undefined,
): void {
  const start = pageStartIndex(messages);
  const startMsg = messages[start];
  const hasActiveSummary =
    startMsg?.role === "user" && Boolean(startMsg.contextSummary?.activePage);
  const beginPair = hasActiveSummary ? undefined : findBeginPair(messages, start);
  messages.splice(start + 1);
  if (hadActivePage && beginPair) {
    messages.push(...beginPair);
  }
  const focusLine = rewind.focus ? `\nFocus: ${rewind.focus}` : "";
  messages.push({
    role: "user",
    content: `[Context Rewound]\nSummary: ${rewind.summary}\nNext: ${rewind.next}${focusLine}`,
    synthetic: true,
  });
}

/**
 * Rewinds dead-end exploration inside the active page back to `pageStartIndex(messages)`
 * while keeping the active page open and disk files untouched.
 */
export async function runInContextRewind(
  messages: Message[],
  results: readonly ToolResult[],
  options: LoopOptions,
  pages: PageRuntime,
): Promise<boolean> {
  let trigger: z.infer<typeof RewindTriggerSchema> | undefined;
  for (const result of results) {
    if (!result.ok) continue;
    const parsed = RewindTriggerSchema.safeParse(result.data);
    if (parsed.success) {
      trigger = parsed.data;
      break;
    }
  }
  if (!trigger) return false;

  applyContextRewind(messages, trigger, pages.active() !== undefined);
  options.toolContext.reads?.clearShownRanges();
  resetStablePrefix(messages);
  options.emit({
    type: "context.rewound",
    summary: trigger.summary,
    next: trigger.next,
    ...(trigger.focus ? { focus: trigger.focus } : {}),
  });
  options.emit({
    type: "context.usage",
    used: contextEstimate(options.system, messages, options.tools),
    window: options.contextWindow,
    reserve: options.reserveTokens,
    source: "estimate",
  });
  return true;
}
