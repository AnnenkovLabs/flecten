import { isObject } from "../util/json";
import type { SseMessage } from "./sse";

function isEmptyChatDelta(choice: unknown): boolean {
  if (!isObject(choice)) return false;
  if (choice.finish_reason != null || "message" in choice) return false;
  const delta = choice.delta;
  if (!isObject(delta)) return true;
  if (Array.isArray(delta.tool_calls) && delta.tool_calls.length > 0) return false;
  if (Array.isArray(delta.reasoning_details) && delta.reasoning_details.length > 0) return false;
  if (typeof delta.refusal === "string" && delta.refusal.length > 0) return false;
  for (const key of ["content", "reasoning_content", "reasoning", "reasoning_text"]) {
    const val = delta[key];
    if (typeof val === "string" && val.length > 0) return false;
    if (Array.isArray(val) && val.length > 0) return false;
  }
  return true;
}

/** Returns false for keepalive pings and empty delta chunks that carry no forward progress. */
export function isSemanticSseProgress(message: SseMessage): boolean {
  if (message.event === "ping") return false;
  const trimmed = message.data.trim();
  if (trimmed.length === 0) return false;
  if (trimmed === "[DONE]") return true;
  if (!trimmed.startsWith("{")) return true;
  try {
    const parsed = JSON.parse(trimmed) as unknown;
    if (!isObject(parsed)) return true;
    if (parsed.type === "ping") return false;
    if (Array.isArray(parsed.choices)) {
      if (parsed.usage !== undefined || parsed.error !== undefined) return true;
      if (parsed.choices.length === 0) return false;
      if (parsed.choices.every(isEmptyChatDelta)) return false;
    }
    return true;
  } catch {
    return true;
  }
}

export function readWithIdleTimeout(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  waitMs: number | undefined,
  configuredTimeoutMs: number | undefined,
  signal: AbortSignal | undefined,
  onTimeout: (timeoutMs: number) => Error,
): ReturnType<ReadableStreamDefaultReader<Uint8Array>["read"]> {
  if (waitMs === undefined || !configuredTimeoutMs || configuredTimeoutMs <= 0)
    return reader.read();
  if (waitMs <= 0) {
    void reader.cancel().catch(() => undefined);
    return Promise.reject(onTimeout(configuredTimeoutMs));
  }
  return new Promise((resolve, reject) => {
    let settled = false;
    const onAbort = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      void reader.cancel().catch(() => undefined);
      reject(
        signal?.reason instanceof Error ? signal.reason : new DOMException("Aborted", "AbortError"),
      );
    };
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      signal?.removeEventListener("abort", onAbort);
      void reader.cancel().catch(() => undefined);
      reject(onTimeout(configuredTimeoutMs));
    }, waitMs);
    if (signal?.aborted) {
      onAbort();
      return;
    }
    signal?.addEventListener("abort", onAbort, { once: true });
    reader.read().then(
      (result) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        signal?.removeEventListener("abort", onAbort);
        resolve(result);
      },
      (error) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        signal?.removeEventListener("abort", onAbort);
        reject(error);
      },
    );
  });
}
