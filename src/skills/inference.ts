import type { z } from "zod";
import type { StructuredOutputFormat } from "../config/schema";
import type { Message, ReasoningEffort, Usage } from "../core/types";
import { TransportError } from "../providers/transport";
import type { ModelProvider } from "../providers/types";
import { parseModelJson } from "../util/model-json";

/** Room for hidden reasoning plus a short answer. */
const MAX_OUTPUT_TOKENS = 16_000;
const ATTEMPTS = 2;

export interface SkillModel {
  provider: ModelProvider;
  providerId: string;
  model: string;
  reasoning?: ReasoningEffort | undefined;
  variant?: string | undefined;
  maxOutputTokens: number;
}

export interface SkillQuestion<T> {
  /** Stable part, identical between questions, so providers can serve it from cache. */
  system: string;
  /** The part that changes with every question. */
  data: string;
  cacheKey: string;
  format: StructuredOutputFormat;
  schema: z.ZodType<T>;
  onUsage(usage: Usage, durationMs: number): void;
  /** The model began to answer, so it has already read the shared prefix. */
  onStart?(): void;
}

async function reply(
  target: SkillModel,
  question: SkillQuestion<unknown>,
  messages: Message[],
  structured: boolean,
  signal: AbortSignal,
): Promise<string> {
  const started = Date.now();
  let text = "";
  let complete = false;
  for await (const event of target.provider.stream(
    {
      model: target.model,
      system: question.system,
      messages,
      tools: [],
      maxTokens: Math.min(MAX_OUTPUT_TOKENS, target.maxOutputTokens),
      promptCacheKey: question.cacheKey,
      ...(structured ? { responseFormat: question.format } : {}),
      ...(target.reasoning ? { reasoning: target.reasoning } : {}),
      ...(target.variant ? { variant: target.variant } : {}),
    },
    signal,
  )) {
    question.onStart?.();
    if (event.type === "text") text += event.delta;
    else if (event.type === "usage")
      question.onUsage(
        {
          input: event.input,
          output: event.output,
          cached: event.cached,
          ...(event.cacheWrite === undefined ? {} : { cacheWrite: event.cacheWrite }),
        },
        Date.now() - started,
      );
    else if (event.type === "done") complete = event.reason === "end";
  }
  signal.throwIfAborted();
  if (!complete) throw new Error("The model stopped before finishing its answer.");
  return text;
}

/**
 * One separate question to a model, answered as validated JSON. It never uses forced tool calls,
 * which several current models reject, and falls back when structured output is unsupported.
 */
export async function askForJson<T>(
  target: SkillModel,
  question: SkillQuestion<T>,
  signal: AbortSignal,
): Promise<T> {
  const messages: Message[] = [{ role: "user", content: question.data }];
  let structured = true;
  for (let attempt = 1; ; attempt++) {
    let text: string;
    try {
      text = await reply(target, question, messages, structured, signal);
    } catch (error) {
      const unsupported =
        structured &&
        error instanceof TransportError &&
        (error.status === 400 || error.status === 422);
      if (!unsupported) throw error;
      structured = false;
      text = await reply(target, question, messages, structured, signal);
    }
    try {
      return question.schema.parse(parseModelJson(text));
    } catch (error) {
      if (attempt >= ATTEMPTS) throw error;
      messages.push(
        { role: "assistant", content: text, reasoning: "", toolCalls: [] },
        {
          role: "user",
          content: `This answer does not match the required JSON format: ${error instanceof Error ? error.message : String(error)}\n\nReply with the corrected JSON object only.`,
        },
      );
    }
  }
}
