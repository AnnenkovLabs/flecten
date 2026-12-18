import { ModelOutputError } from "./output-issue";
import { type ProviderResponse, responseOfError } from "./response";
import { TransportError } from "./transport";
import type { ModelEvent } from "./types";

function isAbortError(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "name" in error &&
    (error as { name?: unknown }).name === "AbortError"
  );
}

/** Stamp the actual route before failover so accounting never borrows the winner's price. */
export async function* providerAttempt(
  source: AsyncIterable<ModelEvent>,
  target: { provider: string; model: string; protocol: string },
): AsyncGenerator<ModelEvent> {
  const identity = {
    provider: target.provider,
    model: target.model,
    attemptId: crypto.randomUUID(),
  };
  const started = Date.now();
  const encoder = new TextEncoder();
  let reported = false;
  let receipt = false;
  let frames = 0;
  let textBytes = 0;
  let reasoningBytes = 0;
  let toolCalls = 0;
  const fallback = (
    outcome: string,
    status: ProviderResponse["status"],
    requested = true,
  ): ProviderResponse => ({
    protocol: target.protocol,
    ...identity,
    requested,
    status,
    outcome,
    frames,
    invalidFrames: 0,
    unsupportedFrames: 0,
    textBytes,
    reasoningBytes,
    toolCalls,
    usage: reported ? "reported" : "missing",
    terminal: status === "complete",
    durationMs: Date.now() - started,
  });
  try {
    for await (const event of source) {
      if (event.type === "usage") {
        reported = true;
        frames += 1;
        yield { ...event, ...identity };
      } else if (event.type === "response") {
        receipt = true;
        yield { type: "response", response: { ...event.response, ...identity, requested: true } };
      } else if (event.type === "done") {
        receipt = true;
        yield {
          ...event,
          response: event.response
            ? { ...event.response, ...identity, requested: true }
            : fallback(event.reason, "complete"),
        };
      } else {
        if (event.type === "text") {
          frames += 1;
          textBytes += encoder.encode(event.delta).byteLength;
        } else if (event.type === "reasoning") {
          frames += 1;
          reasoningBytes += encoder.encode(event.delta).byteLength;
        } else if (event.type === "tool_call") {
          frames += 1;
          toolCalls += 1;
        } else if (event.type === "tool_call_progress") {
          frames += 1;
        }
        yield event;
      }
    }
  } catch (error) {
    if (!receipt) {
      const original = responseOfError(error);
      const requested = !(error instanceof TransportError && error.requested === false);
      const outcome =
        error instanceof ModelOutputError
          ? error.issue
          : error instanceof TransportError
            ? error.reason
            : isAbortError(error)
              ? "aborted"
              : "provider_failure";
      yield {
        type: "response",
        response: original
          ? { ...original, ...identity, requested }
          : fallback(outcome, "failed", requested),
      };
    }
    throw error;
  }
}
