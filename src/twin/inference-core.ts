import type { TwinSnapshot, TwinTraceStep } from "../../shared/twin";
import type { StructuredOutputFormat } from "../config/schema";
import { CommandRepeatTracker } from "../core/loop/command-repeat";
import { RepetitionGuard, RepetitionLoopError } from "../core/loop/repetition";
import { toolMessage } from "../core/loop/tool-message";
import { safeMemoryText } from "../core/memory/sources";
import type { SessionOptions } from "../core/session/options";
import type { ImagePart, Message, ReasoningEffort, ToolCall, Usage } from "../core/types";
import { addUsage } from "../core/types/message";
import { type ProviderResponse, responseOfError } from "../providers/response";
import { TransportError } from "../providers/transport";
import type { ModelProvider } from "../providers/types";
import { TwinInferenceError } from "./inference-error";
import { twinResponse } from "./response";
import { buildTwinToolkit, type TwinToolOptions } from "./tools";

export interface InferenceTarget {
  provider: ModelProvider;
  model: string;
  providerId: string;
  reasoning?: ReasoningEffort | undefined;
  variant?: string | undefined;
  cwd?: string | undefined;
  maxOutputTokens?: number | undefined;
  modalities?: readonly string[] | undefined;
  price(usage: Usage): number | undefined;
  priceFor?(provider: string, model: string): ((usage: Usage) => number | undefined) | undefined;
  /** Limits, context window and image handling for a long-lived agent on this model. */
  session?: Partial<SessionOptions> | undefined;
}

function traceDetail(name: string, args: unknown): string | undefined {
  if (typeof args !== "object" || args === null) return undefined;
  const record = args as Record<string, unknown>;
  const value = name === "bash" ? record.command : (record.pattern ?? record.path);
  return typeof value === "string" ? value : undefined;
}

export async function infer(
  target: InferenceTarget,
  system: string,
  data: string,
  signal: AbortSignal,
  images: ImagePart[] = [],
  toolOptions?: TwinToolOptions,
  onTrace?: (step: TwinTraceStep) => void,
  responseFormat?: StructuredOutputFormat,
) {
  let text = "";
  let complete = false;
  let usage: Usage = { input: 0, output: 0, cached: 0 };
  let observed = false;
  let requested = false;
  let route = { provider: target.providerId, model: target.model };
  const receipts = new Set<string>();
  const charges: Array<Usage & { costUsd?: number }> = [];
  let missingRequests = 0;
  const recordResponse = (response: ProviderResponse): void => {
    const id = response.attemptId ?? response.requestId ?? "unidentified";
    if (receipts.has(id)) return;
    if (!receipts.size) requested = false;
    receipts.add(id);
    requested ||= response.requested !== false;
    if (response.usage === "missing" && response.requested !== false) missingRequests++;
  };
  const measured = (): TwinSnapshot["training"]["usage"] => {
    const missing = missingRequests || Number(!receipts.size && requested && !observed);
    const priced = observed && !missing && charges.every((charge) => charge.costUsd !== undefined);
    return {
      ...usage,
      ...(priced
        ? { costUsd: charges.reduce((total, charge) => total + (charge.costUsd ?? 0), 0) }
        : {}),
      ...(receipts.size ? { charges, missingRequests: missing } : {}),
      ...(!requested && !observed ? { requested: false } : {}),
    };
  };
  const toolkit = buildTwinToolkit(toolOptions);
  const maxTokens = target.maxOutputTokens ?? 16_384;
  const toolLoops = new CommandRepeatTracker();
  let toolLoopHits = 0;
  let forceFinalTurn = false;
  const history: Message[] = [
    { role: "user", content: data, ...(images.length ? { images } : {}) },
  ];
  let useResponseFormat = responseFormat !== undefined;
  try {
    for (let turn = 0; ; turn++) {
      signal.throwIfAborted();
      requested = true;
      text = "";
      let reasoning = "";
      let reasoningNoted = false;
      let providerData: unknown;
      complete = false;
      const toolCalls: ToolCall[] = [];
      const allowTools = !forceFinalTurn && toolkit.specs.length > 0;
      const runStream = async () => {
        const textGuard = new RepetitionGuard();
        const reasoningGuard = new RepetitionGuard();
        const streamAbort = new AbortController();
        const streamSignal = AbortSignal.any([signal, streamAbort.signal]);
        let repetitionError: RepetitionLoopError | undefined;
        try {
          for await (const event of target.provider.stream(
            {
              model: target.model,
              system,
              messages: history,
              tools: allowTools ? toolkit.specs : [],
              ...(allowTools ? { toolChoice: "auto" as const } : {}),
              ...(useResponseFormat && responseFormat ? { responseFormat } : {}),
              maxTokens,
              ...(target.reasoning ? { reasoning: target.reasoning } : {}),
              ...(target.variant ? { variant: target.variant } : {}),
            },
            streamSignal,
          )) {
            if (event.type === "text") {
              text += event.delta;
              const hit = textGuard.push(event.delta);
              if (hit) {
                repetitionError = new RepetitionLoopError(hit, "output");
                streamAbort.abort(repetitionError);
                break;
              }
            }
            if (event.type === "reasoning") {
              reasoning += event.delta;
              if (!reasoningNoted && reasoning.trim().length > 0) {
                reasoningNoted = true;
                onTrace?.({
                  id: `reasoning-${turn}`,
                  kind: "reasoning",
                  label: "Analyzing reactions and patterns",
                  status: "running",
                });
              }
              const hit = reasoningGuard.push(event.delta);
              if (hit) {
                repetitionError = new RepetitionLoopError(hit, "reasoning");
                streamAbort.abort(repetitionError);
                break;
              }
            }
            if (event.type === "usage") {
              observed = true;
              usage = addUsage(usage, event);
              const provider = event.provider ?? route.provider;
              const model = event.model ?? route.model;
              const price =
                target.priceFor?.(provider, model) ??
                (provider === target.providerId && model === target.model
                  ? target.price
                  : undefined);
              const costUsd = price?.(event);
              charges.push({ ...event, ...(costUsd === undefined ? {} : { costUsd }) });
            }
            if (event.type === "route") route = { provider: event.provider, model: event.model };
            if (event.type === "response") recordResponse(event.response);
            if (event.type === "done" && event.response) recordResponse(event.response);
            signal.throwIfAborted();
            if (event.type === "provider_data") {
              providerData = event.data;
            }
            if (event.type === "tool_call") {
              if (!allowTools) throw new Error("Twin extraction cannot execute tools");
              toolCalls.push({
                id: event.id,
                name: event.name,
                args: event.args,
                ...(event.extraContent === undefined ? {} : { extraContent: event.extraContent }),
              });
            }
            if (event.type === "done") {
              complete = event.reason === "end" || (allowTools && event.reason === "tool_use");
            }
          }
        } catch (error) {
          if (repetitionError) throw repetitionError;
          throw error;
        }
        if (repetitionError) throw repetitionError;
        const trailingTextHit = textGuard.finish();
        if (trailingTextHit) throw new RepetitionLoopError(trailingTextHit, "output");
        const trailingReasoningHit = reasoningGuard.finish();
        if (trailingReasoningHit) throw new RepetitionLoopError(trailingReasoningHit, "reasoning");
      };
      try {
        await runStream();
      } catch (streamError) {
        if (
          useResponseFormat &&
          streamError instanceof TransportError &&
          (streamError.status === 400 || streamError.status === 422)
        ) {
          useResponseFormat = false;
          text = "";
          reasoning = "";
          providerData = undefined;
          complete = false;
          toolCalls.length = 0;
          await runStream();
        } else {
          throw streamError;
        }
      }
      if (reasoningNoted) {
        onTrace?.({
          id: `reasoning-${turn}`,
          kind: "reasoning",
          label: "Analyzing reactions and patterns",
          detail: reasoning.trim().slice(0, 180),
          status: "done",
        });
      }
      signal.throwIfAborted();
      if (toolCalls.length > 0 && allowTools) {
        history.push({
          role: "assistant",
          content: text,
          reasoning,
          toolCalls,
          ...(providerData === undefined ? {} : { providerData }),
        });
        for (const call of toolCalls) {
          const detail = traceDetail(call.name, call.args);
          onTrace?.({
            id: call.id,
            kind: "tool",
            label: call.name,
            ...(detail
              ? { detail: safeMemoryText(detail, toolOptions?.secrets ?? []).slice(0, 300) }
              : {}),
            status: "running",
          });
          const rawResult = await toolkit.run(call, signal);
          const loopHit = toolLoops.observe(call, rawResult);
          const result = loopHit
            ? {
                ...rawResult,
                notice: [rawResult.notice, loopHit.notice].filter(Boolean).join("\n\n"),
              }
            : rawResult;
          if (loopHit) {
            toolLoopHits += 1;
            if (toolLoopHits >= 2) forceFinalTurn = true;
          }
          onTrace?.({
            id: call.id,
            kind: "tool",
            label: call.name,
            ...(detail
              ? { detail: safeMemoryText(detail, toolOptions?.secrets ?? []).slice(0, 300) }
              : {}),
            status: result.ok ? "done" : "error",
          });
          history.push(toolMessage(call, result));
        }
        continue;
      }
      if (!complete) throw new Error("Twin response was incomplete. No candidates were saved.");
      return { value: twinResponse(text), usage: measured() };
    }
  } catch (error) {
    const response = responseOfError(error);
    if (response && !receipts.size) recordResponse(response);
    throw new TwinInferenceError(error, measured(), target.providerId, target.model);
  }
}

export function checked<T>(
  target: InferenceTarget,
  usage: TwinSnapshot["training"]["usage"],
  validate: () => T,
): T {
  try {
    return validate();
  } catch (error) {
    throw new TwinInferenceError(error, usage, target.providerId, target.model);
  }
}
