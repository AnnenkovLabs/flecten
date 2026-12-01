import { HarnessError } from "../errors";
import { isObject } from "../util/json";
import {
  assessStream,
  type StreamErrorKind,
  type StreamFinishReason,
  StreamTracker,
} from "./stream-recovery";
import type { ModelEvent, StopReason } from "./types";

const RATE_LIMIT_ERROR_CODES = new Set([
  "rate_limit",
  "rate_limit_error",
  "rate_limit_exceeded",
  "rate_limited",
  "upstream_rate_limited",
  "too_many_requests",
  "resource_exhausted",
  "quota_exceeded",
]);

export const NON_RETRYABLE_ERROR_CODES = new Set([
  "invalid_request",
  "invalid_request_error",
  "bad_request",
  "authentication_error",
  "permission_error",
  "not_found_error",
  "context_length_exceeded",
  "context_window_exceeded",
  "token_limit_exceeded",
  "max_tokens_exceeded",
  "request_too_large",
  "string_above_max_length",
  "content_policy_violation",
  "insufficient_quota",
  "insufficient_credits",
  "billing_hard_limit_reached",
  "billing_not_active",
  "payment_required",
]);

export interface ClassifiedStreamError {
  kind: StreamErrorKind;
  message: string;
  providerCode?: string;
  status?: number;
}

const ANTHROPIC_OVERFLOW_PHRASES = [
  "prompt is too long",
  "exceed context limit",
  "maximum context length",
  "context length exceeded",
  "too many tokens",
];

const GEMINI_OVERFLOW_PHRASES = [
  "input token count",
  "exceeds the maximum number of tokens",
  "token count exceeds",
];

/** Detects Anthropic and Gemini context overflow payloads from HTTP status and structured JSON. */
export function isContextOverflowPayload(
  status: number | undefined,
  parsedOrBody: unknown,
): boolean {
  let value = parsedOrBody;
  if (typeof value === "string") {
    try {
      value = JSON.parse(value) as unknown;
    } catch {
      return false;
    }
  }
  if (!isObject(value)) return false;
  const err = isObject(value.error) ? value.error : value;
  const rawMessage = typeof err.message === "string" ? err.message.toLowerCase() : "";
  if (rawMessage.length === 0) return false;
  const errType = typeof err.type === "string" ? err.type.trim().toLowerCase() : "";
  const errStatus = typeof err.status === "string" ? err.status.trim().toUpperCase() : "";
  const httpStatus =
    typeof err.status === "number" ? err.status : typeof err.code === "number" ? err.code : status;

  if (
    (errType === "invalid_request_error" || httpStatus === 400) &&
    ANTHROPIC_OVERFLOW_PHRASES.some((phrase) => rawMessage.includes(phrase))
  ) {
    return true;
  }
  if (
    (errStatus === "INVALID_ARGUMENT" || httpStatus === 400) &&
    GEMINI_OVERFLOW_PHRASES.some((phrase) => rawMessage.includes(phrase))
  ) {
    return true;
  }
  return false;
}

export function classifyStreamError(
  payload: unknown,
  fallback = "provider returned a stream error",
): ClassifiedStreamError {
  const err = isObject(payload) && isObject(payload.error) ? payload.error : payload;
  if (typeof err === "string" && err.trim().length > 0) {
    return { kind: "server", message: err.trim() };
  }
  if (!isObject(err)) return { kind: "server", message: fallback };
  const rawMessage = typeof err.message === "string" ? err.message.trim() : "";
  const code = typeof err.code === "string" ? err.code.trim().toLowerCase() : "";
  const type = typeof err.type === "string" ? err.type.trim().toLowerCase() : "";
  const status = typeof err.status === "number" ? err.status : undefined;
  const overflow = isContextOverflowPayload(status, payload);
  const markers = [code, type].filter(Boolean);
  const providerCode = overflow
    ? "context_length_exceeded"
    : (markers.find((m) => NON_RETRYABLE_ERROR_CODES.has(m)) ?? (code || type || undefined));
  let kind: StreamErrorKind = "server";
  if (status === 429 || markers.some((m) => RATE_LIMIT_ERROR_CODES.has(m))) {
    kind = "rate_limit";
  } else if (
    overflow ||
    (status !== undefined && status >= 400 && status < 500 && status !== 408 && status !== 429) ||
    markers.some((m) => NON_RETRYABLE_ERROR_CODES.has(m))
  ) {
    kind = "unknown";
  }
  const tag = code && code !== type ? `${type || "error"} (${code})` : type || code;
  const message = rawMessage
    ? tag
      ? `${tag}: ${rawMessage}`
      : rawMessage
    : tag
      ? `${fallback} (${tag})`
      : fallback;
  return {
    kind,
    message,
    ...(providerCode ? { providerCode } : {}),
    ...(status !== undefined ? { status } : {}),
  };
}

export interface SseMessage {
  event: string;
  data: string;
}

function isStopReason(reason: StreamFinishReason): reason is StopReason {
  return reason === "end" || reason === "tool_use" || reason === "max_tokens";
}

function retryKind(kind: StreamErrorKind): "network" | "rate_limit" | "server" | "unknown" {
  if (kind === "timeout" || kind === "network") return "network";
  if (kind === "rate_limit") return "rate_limit";
  if (kind === "server") return "server";
  return "unknown";
}

export interface StreamErrorOptions {
  cause?: unknown;
  providerCode?: string | undefined;
  status?: number | undefined;
}

export class StreamError extends HarnessError {
  readonly kind: "network" | "rate_limit" | "server" | "unknown";
  readonly retryable: boolean;
  readonly providerCode: string | undefined;
  readonly status: number | undefined;

  constructor(message: string, kind: StreamErrorKind, options: StreamErrorOptions = {}) {
    super(
      options.providerCode &&
        (options.providerCode === "context_length_exceeded" ||
          options.providerCode === "context_window_exceeded" ||
          options.providerCode === "token_limit_exceeded" ||
          options.providerCode === "max_tokens_exceeded" ||
          options.providerCode === "request_too_large" ||
          options.providerCode === "string_above_max_length")
        ? "context_overflow"
        : "provider_failed",
      message,
      options.cause === undefined ? undefined : { cause: options.cause },
    );
    this.name = "StreamError";
    this.kind = retryKind(kind);
    this.retryable = this.kind !== "unknown";
    this.providerCode = options.providerCode;
    this.status = options.status;
  }
}

export class StreamEvents {
  private readonly tracker = new StreamTracker();

  emit(event: ModelEvent): ModelEvent {
    this.tracker.feed(event);
    return event;
  }

  done(reason: StreamFinishReason): ModelEvent {
    this.tracker.feed({ type: "done", reason });
    if (!isStopReason(reason)) {
      const assessment = assessStream(this.tracker);
      const policy =
        reason === "refusal" || reason === "content_filter" || reason === "safety"
          ? { providerCode: "content_policy_violation" }
          : undefined;
      throw new StreamError(`provider stream stopped: ${assessment.reason}`, "unknown", policy);
    }
    return { type: "done", reason };
  }

  fail(kind: StreamErrorKind, message: string, options: StreamErrorOptions = {}): never {
    this.tracker.feed({ type: "error", kind, message });
    const assessment = assessStream(this.tracker);
    const detail = message && !assessment.reason.includes(message) ? `: ${message}` : "";
    throw new StreamError(`provider stream failed: ${assessment.reason}${detail}`, kind, options);
  }

  requireDone(terminal: string): void {
    if (this.tracker.sawDone) return;
    this.tracker.feed({
      type: "error",
      kind: "network",
      message: `stream ended before ${terminal}`,
    });
    const assessment = assessStream(this.tracker);
    throw new StreamError(
      `provider stream incomplete: ${assessment.reason}; missing ${terminal}`,
      "network",
    );
  }

  interrupted(error: unknown, terminal: string): never {
    if (error instanceof HarnessError) throw error;
    const message = error instanceof Error ? error.message : String(error);
    this.tracker.feed({ type: "error", kind: "network", message });
    const assessment = assessStream(this.tracker);
    throw new StreamError(
      `provider stream incomplete: ${assessment.reason}; interrupted before ${terminal}`,
      "network",
      { cause: error },
    );
  }
}

function readWithIdleTimeout(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  idleTimeoutMs: number | undefined,
  signal: AbortSignal | undefined,
): ReturnType<ReadableStreamDefaultReader<Uint8Array>["read"]> {
  if (!idleTimeoutMs || idleTimeoutMs <= 0) return reader.read();
  return new Promise((resolve, reject) => {
    let settled = false;
    const onAbort = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(
        signal?.reason instanceof Error ? signal.reason : new DOMException("Aborted", "AbortError"),
      );
    };
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      signal?.removeEventListener("abort", onAbort);
      void reader.cancel().catch(() => undefined);
      reject(new StreamError(`provider stream stalled after ${idleTimeoutMs}ms`, "timeout"));
    }, idleTimeoutMs);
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

export async function* parseSse(
  body: ReadableStream<Uint8Array>,
  signal?: AbortSignal,
  idleTimeoutMs?: number,
): AsyncGenerator<SseMessage> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  let skipLf = false;
  let event = "";
  let data: string[] = [];

  function* dispatch(): Generator<SseMessage> {
    if (data.length > 0) {
      yield { event, data: data.join("\n") };
    }
    event = "";
    data = [];
  }

  function* consumeLine(line: string): Generator<SseMessage> {
    if (line.length === 0) {
      yield* dispatch();
      return;
    }
    if (line.startsWith(":")) return;
    if (line.startsWith("event:")) {
      event = line.slice(6).trim();
      return;
    }
    if (line.startsWith("data:")) {
      const value = line.slice(5);
      data.push(value.startsWith(" ") ? value.slice(1) : value);
    }
  }

  try {
    while (!signal?.aborted) {
      const { done, value } = await readWithIdleTimeout(reader, idleTimeoutMs, signal);
      if (done) break;
      const chunk = decoder.decode(value, { stream: true });
      let cursor = 0;
      if (skipLf) {
        skipLf = false;
        if (chunk.startsWith("\n")) cursor = 1;
      }
      while (cursor < chunk.length) {
        const lf = chunk.indexOf("\n", cursor);
        const cr = chunk.indexOf("\r", cursor);
        let nl = -1;
        if (lf >= 0 && cr >= 0) nl = Math.min(lf, cr);
        else nl = lf >= 0 ? lf : cr;
        if (nl < 0) {
          buffer += chunk.slice(cursor);
          break;
        }
        const line = buffer.length > 0 ? buffer + chunk.slice(cursor, nl) : chunk.slice(cursor, nl);
        buffer = "";
        yield* consumeLine(line);
        if (chunk[nl] === "\r") {
          if (nl + 1 < chunk.length) {
            cursor = chunk[nl + 1] === "\n" ? nl + 2 : nl + 1;
          } else {
            skipLf = true;
            cursor = nl + 1;
          }
        } else {
          cursor = nl + 1;
        }
      }
    }
    buffer += decoder.decode();
    if (buffer.length > 0) {
      yield* consumeLine(buffer);
    }
    yield* dispatch();
    if (signal?.aborted) {
      throw signal.reason instanceof Error
        ? signal.reason
        : new DOMException("Aborted", "AbortError");
    }
  } finally {
    reader.releaseLock();
  }
}
