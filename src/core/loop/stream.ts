import { estimateMessages, PROFILE_4 } from "../../context";
import { splitSystemParts } from "../../context/prompt-budget";
import { ModelOutputError } from "../../providers/output-issue";
import { responseOfError } from "../../providers/response";
import { TransportError } from "../../providers/transport";
import { NAME_ALIASES as TOOL_NAME_ALIASES } from "../../tools/repair/aliases";
import { TranslationStream } from "../../translation/stream";
import { serviceModelStream } from "../services/model";
import type { AssistantMessage, Message, ToolCall, Usage } from "../types";
import { addUsage } from "../types/message";
import { contextEstimate, effectiveWorkingSetLimit, recordProviderContextTokens } from "./context";
import { toContextMessages } from "./context-messages";
import { DeltaFrames } from "./delta-frames";
import type { RecoveryRequest } from "./output-recovery";
import { calibratedTokenEstimate } from "./prefix-guard";
import { RepetitionGuard, type RepetitionLoopHit } from "./repetition";
import { SpeculativeReadDispatcher } from "./stream-dispatch";
import type { LoopEvent, LoopOptions } from "./types";

import { visionMessages } from "./vision";

const STREAM_IDLE_TIMEOUT_MS = 10 * 60_000;

export function startStreamIdleTimeout(
  signal: AbortSignal,
  timeoutMs = STREAM_IDLE_TIMEOUT_MS,
): {
  signal: AbortSignal;
  abort: (reason?: unknown) => void;
  touch: (delayMs?: number) => void;
  isTimedOut: () => boolean;
  done: () => void;
} {
  const controller = new AbortController();
  let timedOut = false;
  let closed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const schedule = (waitMs: number): void => {
    if (closed || controller.signal.aborted) return;
    clearTimeout(timer);
    timer = setTimeout(
      () => {
        timedOut = true;
        controller.abort(
          new TransportError("provider request timed out", { reason: "timeout", retryable: true }),
        );
      },
      Math.max(1, waitMs),
    );
  };
  schedule(timeoutMs);
  const combined = AbortSignal.any([signal, controller.signal]);
  return {
    signal: combined,
    abort: (reason?: unknown) => {
      closed = true;
      clearTimeout(timer);
      controller.abort(reason);
    },
    touch: (delayMs = 0) => schedule(delayMs > 0 ? delayMs + timeoutMs : timeoutMs),
    isTimedOut: () => timedOut,
    done: () => {
      closed = true;
      clearTimeout(timer);
    },
  };
}

export interface StreamedTurn {
  message: AssistantMessage;
  usage: Usage;
  stopReason: string;
  display?: { text: string; reasoning: string };
  repetitionLoop?: { hit: RepetitionLoopHit; channel: "output" | "reasoning" };
  speculative?: SpeculativeReadDispatcher;
}

export async function streamAssistant(
  messages: Message[],
  options: Pick<
    LoopOptions,
    | "contextWindow"
    | "dictionary"
    | "hooks"
    | "language"
    | "maxTokens"
    | "memory"
    | "progressProbe"
    | "budgetExhausted"
    | "provider"
    | "reasoning"
    | "reserveTokens"
    | "signal"
    | "stopSignal"
    | "system"
    | "systemParts"
    | "tools"
    | "variant"
    | "workingSetTokens"
  > & {
    parallelTools?: boolean | undefined;
    toolContext: Partial<LoopOptions["toolContext"]> &
      Pick<LoopOptions["toolContext"], "inspectImage" | "services"> & {
        sessionId?: string | undefined;
      };
  },
  usage: Usage,
  emitEvent: (event: LoopEvent) => void,
  repair?: RecoveryRequest,
): Promise<StreamedTurn> {
  const frames = new DeltaFrames(emitEvent);
  const emit = frames.push;
  const effectiveCeiling = effectiveWorkingSetLimit(
    options.contextWindow,
    options.reserveTokens,
    options.workingSetTokens,
  );
  const history = repair?.omit ? messages.slice(0, -repair.omit) : messages;
  const repairTokens = repair
    ? estimateMessages(toContextMessages([repair.notice]), PROFILE_4).tokens
    : 0;
  const availableRoom = Math.max(
    0,
    effectiveCeiling - contextEstimate(options.system, history, options.tools) - repairTokens - 160,
  );
  const dictionary = await options.dictionary?.delivery(availableRoom);
  const dictionaryTokens = dictionary ? estimateMessages([dictionary], PROFILE_4).tokens : 0;
  const memoryRoom = options.memory
    ? Math.max(0, Math.min(1200, availableRoom - dictionaryTokens))
    : 0;
  const delivery = await options.memory?.refresh(memoryRoom);
  const pushedDelivery = delivery
    ? ({
        role: "user",
        content: delivery.text,
        synthetic: true,
        memoryReferences: delivery.references,
      } satisfies Message)
    : undefined;
  if (delivery && pushedDelivery) {
    messages.push(pushedDelivery);
    if (history !== messages) history.push(pushedDelivery);
    emit({ type: "memory.context", ...delivery });
  }
  const dictionaryMessage = dictionary
    ? ({ ...dictionary, ephemeral: true } as Message & { ephemeral?: boolean })
    : undefined;
  const requestMessages = dictionaryMessage || repair ? [...history] : messages;
  if (dictionaryMessage) requestMessages.push(dictionaryMessage);
  if (repair) requestMessages.push(repair.notice);
  const ephemeralTokens = dictionaryTokens + repairTokens;
  if (dictionary || repair)
    emit({
      type: "context.usage",
      used: contextEstimate(options.system, requestMessages, options.tools),
      window: options.contextWindow,
      reserve: options.reserveTokens,
      source: "estimate",
    });
  const modelMessages = await visionMessages(
    requestMessages,
    options.toolContext.inspectImage,
    options.signal,
  );
  const sessionId = options.toolContext.sessionId;
  const splitSystem = splitSystemParts(options.system, options.systemParts);
  const rawEstimate = contextEstimate(options.system, modelMessages, options.tools);
  const calibratedBase = calibratedTokenEstimate(
    history,
    Math.max(0, rawEstimate - ephemeralTokens),
  );
  const requestEstimate = Math.max(rawEstimate, calibratedBase + ephemeralTokens);
  const parallel = repair?.singleStep ? false : options.parallelTools;
  const request = {
    model: options.provider.model,
    system: splitSystem.staticText,
    ...(splitSystem.dynamicText.length > 0 ? { systemDynamic: splitSystem.dynamicText } : {}),
    messages: modelMessages,
    ...options.tools.modelTools(),
    toolAliases: TOOL_NAME_ALIASES,
    maxTokens: Math.max(1, Math.min(options.maxTokens, options.contextWindow - requestEstimate)),
    ...(options.reasoning ? { reasoning: options.reasoning } : {}),
    ...(options.variant ? { variant: options.variant } : {}),
    ...(parallel === undefined ? {} : { parallelToolCalls: parallel }),
    ...(sessionId ? { promptCacheKey: `flecten:${sessionId}` } : {}),
  };

  let text = "";
  let reasoning = "";
  let providerData: unknown;
  const toolCalls: ToolCall[] = [];
  const speculative = repair?.singleStep ? undefined : SpeculativeReadDispatcher.create(options);
  let terminal = false;
  const callIds = new Set<string>();
  let stopReason = "end";
  let responseReported = false;
  const receipts = new Set<string>();
  let currentUsage = usage;
  let route: { provider?: string; model: string } = { model: options.provider.model };
  let receipt: Usage | undefined;
  let turnInput = 0;
  let turnReplayableOutput = 0;
  let requestTokens = 0;
  let usageReported = false;
  let missingReported = false;
  let textStarted = false;
  const emitText = (text: string): void => {
    if (text.length === 0) return;
    if (!textStarted) {
      textStarted = true;
      emit({ type: "message.started" });
    }
    emit({ type: "message.delta", text });
  };
  const guard = startStreamIdleTimeout(options.signal);
  const textGuard = new RepetitionGuard();
  const reasoningGuard = new RepetitionGuard();
  let repetitionLoop: StreamedTurn["repetitionLoop"];
  const presentation =
    options.language && new Intl.Locale(options.language.language).language !== "en"
      ? new TranslationStream(options.language, (kind, text) => {
          if (kind === "text") emitText(text);
          else emit({ type: "reasoning.delta", text });
        })
      : undefined;
  let display: StreamedTurn["display"];
  const recordResponse = (response: import("../../providers/response").ProviderResponse): void => {
    const key = response.attemptId ?? response.requestId ?? "unidentified";
    if (receipts.has(key)) return;
    receipts.add(key);
    responseReported = true;
    emit({ type: "provider.response", response });
    if (response.usage === "missing" && response.requested !== false) {
      const provider = response.provider ?? route.provider;
      emit({
        type: "usage.unavailable",
        ...(provider ? { provider } : {}),
        model: response.model ?? route.model,
      });
      missingReported = true;
    }
  };

  try {
    for await (const event of serviceModelStream(
      options.provider,
      request,
      guard.signal,
      options.toolContext.services,
      (attempt, delayMs) => {
        guard.touch(delayMs);
        emit({
          type: "provider.retry",
          kind: "rate_limit",
          attempt,
          delayMs,
          until: Date.now() + delayMs,
          reason: "provider rate limit reset window",
        });
      },
    )) {
      guard.touch();
      if (event.type === "response") {
        recordResponse(event.response);
      } else if (event.type === "text") {
        text += event.delta;
        const hit = textGuard.push(event.delta);
        if (hit) {
          repetitionLoop = { hit, channel: "output" };
          stopReason = "repetition_loop";
          guard.abort();
          break;
        }
        if (presentation) presentation.push("text", event.delta);
        else emitText(event.delta);
      } else if (event.type === "reasoning") {
        reasoning += event.delta;
        const hit = reasoningGuard.push(event.delta);
        if (hit) {
          repetitionLoop = { hit, channel: "reasoning" };
          stopReason = "repetition_loop";
          guard.abort();
          break;
        }
        if (presentation) presentation.push("reasoning", event.delta);
        else emit({ type: "reasoning.delta", text: event.delta });
      } else if (event.type === "tool_call") {
        const call: ToolCall = {
          id: event.id,
          name: event.name,
          args: event.args,
          ...(event.extraContent === undefined ? {} : { extraContent: event.extraContent }),
        };
        toolCalls.push(call);
        if (call.id && !callIds.has(call.id)) speculative?.dispatch(call);
        callIds.add(call.id);
      } else if (event.type === "provider_data") {
        providerData = event.data;
      } else if (event.type === "tool_call_progress") {
        emit({
          type: "tool_call.progress",
          index: event.index,
          ...(event.name ? { name: event.name } : {}),
          ...(event.delta ? { delta: event.delta } : {}),
        });
      } else if (event.type === "usage") {
        receipt = event;
        usageReported = true;
        const replayableOutput = Math.max(0, event.output - (event.reasoning ?? 0));
        if (event.input > 0) turnInput = event.input;
        if (replayableOutput > 0 || event.output > 0) turnReplayableOutput = replayableOutput;
        requestTokens = turnInput + turnReplayableOutput;
        currentUsage = addUsage(currentUsage, {
          input: event.input,
          output: event.output,
          cached: event.cached,
          ...(event.reasoning === undefined ? {} : { reasoning: event.reasoning }),
          ...(event.cacheWrite === undefined ? {} : { cacheWrite: event.cacheWrite }),
        });
        emit({
          type: "usage",
          ...(event.provider
            ? { provider: event.provider }
            : route.provider
              ? { provider: route.provider }
              : {}),
          model: event.model ?? route.model,
          usage: {
            input: event.input,
            output: event.output,
            cached: event.cached,
            ...(event.reasoning === undefined ? {} : { reasoning: event.reasoning }),
            ...(event.cacheWrite === undefined ? {} : { cacheWrite: event.cacheWrite }),
          },
        });
      } else if (event.type === "route") {
        route = { provider: event.provider, model: event.model };
        turnInput = 0;
        turnReplayableOutput = 0;
        requestTokens = 0;
        emit({
          type: "model.fallback",
          provider: event.provider,
          model: event.model,
          reason: event.reason,
        });
      } else if (event.type === "done") {
        terminal = true;
        stopReason = event.reason;
        if (event.response) recordResponse(event.response);
      }
    }
    if (!repetitionLoop) {
      if (!terminal) throw new ModelOutputError("missing_terminal");
      if (callIds.size !== toolCalls.length) throw new ModelOutputError("duplicate_tool_call_id");
      if (toolCalls.some((call) => !call.id.trim() || !call.name.trim()))
        throw new ModelOutputError("incomplete_tool_call");
      if (stopReason === "tool_use" && !toolCalls.length)
        throw new ModelOutputError("missing_tool_call");
      const trailingText = textGuard.finish();
      const trailingReasoning = trailingText ? undefined : reasoningGuard.finish();
      if (trailingText) {
        repetitionLoop = { hit: trailingText, channel: "output" };
        stopReason = "repetition_loop";
      } else if (trailingReasoning) {
        repetitionLoop = { hit: trailingReasoning, channel: "reasoning" };
        stopReason = "repetition_loop";
      }
    }
    if (!repetitionLoop) {
      try {
        display = await presentation?.finish();
      } catch {
        options.signal.throwIfAborted();
        emit({ type: "message.reset", reason: "translation_failed" });
        emit({ type: "reasoning.delta", text: reasoning });
        emitText(text);
        display = { text, reasoning };
      }
    }
  } catch (error) {
    if (!repetitionLoop) {
      speculative?.cancelAll();
      if (pushedDelivery && messages.at(-1) === pushedDelivery) {
        messages.pop();
      }
      const response = responseOfError(error);
      if (response && !responseReported) recordResponse(response);
      if (guard.isTimedOut() && !options.signal.aborted) {
        throw new TransportError("provider request timed out", {
          reason: "timeout",
          retryable: true,
          cause: error,
        });
      }
      throw error;
    }
  } finally {
    if (!usageReported && !missingReported && !responseReported)
      emit({ type: "usage.unavailable", ...route });
    await presentation?.cancel();
    frames.flush();
    guard.done();
  }
  if (repetitionLoop) {
    speculative?.cancelAll();
  } else if (stopReason === "max_tokens" && toolCalls.length > 0) {
    const tail = toolCalls[toolCalls.length - 1];
    if (tail) speculative?.cancel(tail.id);
  }
  if (requestTokens > 0) {
    recordProviderContextTokens(
      messages,
      Math.max(0, requestTokens - ephemeralTokens),
      messages.length + 1,
    );
    // The provider count of this request plus its answer is what the next request starts from.
    emit({
      type: "context.usage",
      used: requestTokens,
      window: options.contextWindow,
      reserve: options.reserveTokens,
      source: "provider",
    });
  }

  if (
    options.progressProbe &&
    receipt &&
    !route.provider &&
    stopReason === "tool_use" &&
    toolCalls.length &&
    !options.budgetExhausted?.()
  ) {
    options.progressProbe({
      request,
      provider: options.provider,
      services: options.toolContext.services,
      signal: options.signal,
      stopSignal: options.stopSignal,
      usage: receipt,
      emit: emitEvent,
    });
  }
  return {
    message: {
      role: "assistant",
      ...(options.language ? { workingLanguage: "en" as const } : {}),
      content: text,
      reasoning,
      // Replay and state tracking must see the same arguments as the executor.
      // Keep rejected and truncated payloads intact for correction.
      toolCalls:
        stopReason === "max_tokens" || repetitionLoop
          ? toolCalls
          : toolCalls.map((call) => options.tools.prepare(call).call ?? call),
      ...(providerData === undefined ? {} : { providerData }),
    },
    usage: currentUsage,
    stopReason,
    ...(display ? { display } : {}),
    ...(repetitionLoop ? { repetitionLoop } : {}),
    ...(speculative && !repetitionLoop ? { speculative } : {}),
  };
}
