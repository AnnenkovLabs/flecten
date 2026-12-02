import { HarnessError } from "../errors";
import { isObject } from "../util/json";
import type { LimitKind } from "./limit-windows";
import { parseRateLimit, type RateLimitState, recordRateLimit } from "./rate-limit";
import { isSemanticSseProgress, readWithIdleTimeout } from "./sse-idle";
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
  "usage_limit_reached",
  "usage_limit_exceeded",
]);

export const NON_RETRYABLE_ERROR_CODES = new Set([
  "invalid_request",
  "invalid_request_error",
  "invalid_argument",
  "failed_precondition",
  "bad_request",
  "authentication_error",
  "unauthenticated",
  "permission_error",
  "permission_denied",
  "not_found",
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
  "billing_error",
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
  const statusText = typeof err.status === "string" ? err.status.trim().toLowerCase() : "";
  const status =
    typeof err.status === "number"
      ? err.status
      : typeof err.code === "number"
        ? err.code
        : undefined;
  const overflow = isContextOverflowPayload(status, payload);
  const markers = [code, type, statusText].filter(Boolean);
  const nonRetryableMarker = markers.find((m) => NON_RETRYABLE_ERROR_CODES.has(m));
  const rateLimitMarker = markers.find((m) => RATE_LIMIT_ERROR_CODES.has(m));
  const providerCode = overflow
    ? "context_length_exceeded"
    : status === 402
      ? (nonRetryableMarker ?? "payment_required")
      : (nonRetryableMarker ?? rateLimitMarker ?? (code || type || statusText || undefined));
  let kind: StreamErrorKind = "server";
  if (
    overflow ||
    status === 402 ||
    nonRetryableMarker !== undefined ||
    (status !== undefined && status >= 400 && status < 500 && status !== 408 && status !== 429)
  ) {
    kind = "unknown";
  } else if (status === 429 || rateLimitMarker !== undefined) {
    kind = "rate_limit";
  }
  const primary = type || statusText;
  const tag = code && code !== primary ? `${primary || "error"} (${code})` : primary || code;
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

/** Extracts rate-limit/cooldown metadata from HTTP 200 SSE errors and records cooldowns. */
export function recordSseRateLimit(
  payload: unknown,
  runtime: { providerId?: string },
  model?: string,
  quotaGroup?: string,
  statusHint?: number,
): RateLimitState | undefined {
  const limit = parseRateLimit({
    ...(statusHint === undefined ? {} : { status: statusHint }),
    body: payload,
  });
  if (!limit?.limited) return undefined;
  if (runtime.providerId) {
    recordRateLimit(runtime.providerId, limit, model, quotaGroup);
  }
  return limit;
}

export interface SseMessage {
  event: string;
  data: string;
}

function isStopReason(reason: StreamFinishReason): reason is StopReason {
  return reason === "end" || reason === "tool_use" || reason === "max_tokens";
}

function retryKind(
  kind: StreamErrorKind,
): "network" | "timeout" | "rate_limit" | "server" | "unknown" {
  if (kind === "timeout") return "timeout";
  if (kind === "network") return "network";
  if (kind === "rate_limit") return "rate_limit";
  if (kind === "server") return "server";
  return "unknown";
}

export interface StreamErrorOptions {
  cause?: unknown;
  providerCode?: string | undefined;
  status?: number | undefined;
  retryAfterMs?: number | undefined;
  resetAt?: number | undefined;
  limitKind?: LimitKind | undefined;
}

export class StreamError extends HarnessError {
  readonly kind: "network" | "timeout" | "rate_limit" | "server" | "unknown";
  readonly retryable: boolean;
  readonly providerCode: string | undefined;
  readonly status: number | undefined;
  readonly retryAfterMs: number | undefined;
  readonly resetAt: number | undefined;
  readonly limitKind: LimitKind | undefined;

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
    this.retryable = this.kind !== "unknown" && options.limitKind !== "billing";
    this.providerCode = options.providerCode;
    this.status = options.status;
    this.retryAfterMs = options.retryAfterMs;
    this.resetAt = options.resetAt;
    this.limitKind = options.limitKind;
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

export async function* parseSse(
  body: ReadableStream<Uint8Array>,
  signal?: AbortSignal,
  idleTimeoutMs?: number,
): AsyncGenerator<SseMessage> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  const hasIdleTimeout = typeof idleTimeoutMs === "number" && idleTimeoutMs > 0;
  let progressDeadline = hasIdleTimeout ? Date.now() + idleTimeoutMs : undefined;
  let streamDone = false;
  let buffer = "";
  let skipLf = false;
  let event = "";
  let data: string[] = [];

  function* dispatch(): Generator<SseMessage> {
    if (data.length > 0) {
      const msg: SseMessage = { event, data: data.join("\n") };
      if (hasIdleTimeout && isSemanticSseProgress(msg)) {
        progressDeadline = Date.now() + idleTimeoutMs;
      }
      yield msg;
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
      const remaining = progressDeadline === undefined ? undefined : progressDeadline - Date.now();
      const { done, value } = await readWithIdleTimeout(
        reader,
        remaining,
        idleTimeoutMs,
        signal,
        (ms) => new StreamError(`provider stream stalled after ${ms}ms`, "timeout"),
      );
      if (done) {
        streamDone = true;
        break;
      }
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
    if (!streamDone) {
      await reader.cancel().catch(() => undefined);
    }
    try {
      reader.releaseLock();
    } catch {}
  }
}
