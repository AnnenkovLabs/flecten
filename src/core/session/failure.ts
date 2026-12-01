import { HarnessError, LimitError, MissingKeyError } from "../../errors";
import { ProviderFailure } from "../../providers/failover";
import { ProviderResponseError } from "../../providers/response";
import { StreamError } from "../../providers/sse";
import { TransportError } from "../../providers/transport";
import { RetryPolicy } from "../goal/retry";
import type { Event, SessionId } from "../types";

export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Eight network attempts with backoff from 1 s to 30 s ride out about two minutes of outage.
 * Limits wait for their reset separately and do not use this budget.
 */
export function sessionRetryPolicy(): RetryPolicy {
  return new RetryPolicy({ maxAttempts: 8, baseDelayMs: 1_000, circuitBreakerThreshold: 9 });
}

function errorMetadata(error: unknown, depth = 0): { status?: number; providerCode?: string } {
  if (depth > 4 || typeof error !== "object" || error === null) return {};
  const record = error as Record<string, unknown>;
  const status = typeof record.status === "number" ? record.status : undefined;
  const providerCode =
    typeof record.providerCode === "string" && record.providerCode.length > 0
      ? record.providerCode
      : undefined;
  if (status !== undefined && providerCode !== undefined) return { status, providerCode };
  const nested = "cause" in record ? errorMetadata(record.cause, depth + 1) : {};
  return {
    ...(status !== undefined
      ? { status }
      : nested.status !== undefined
        ? { status: nested.status }
        : {}),
    ...(providerCode !== undefined
      ? { providerCode }
      : nested.providerCode !== undefined
        ? { providerCode: nested.providerCode }
        : {}),
  };
}

function errorReason(error: unknown): {
  reason?: string;
  status?: number;
  providerCode?: string;
} {
  const meta = errorMetadata(error);
  if (error instanceof MissingKeyError) return { reason: "missing_api_key", ...meta };
  if (error instanceof LimitError) return { reason: `limit_${error.limit}`, ...meta };
  if (error instanceof ProviderFailure) return { reason: `provider_${error.kind}`, ...meta };
  if (error instanceof ProviderResponseError) {
    return { reason: `stream_${error.response.outcome}`, ...meta };
  }
  if (error instanceof StreamError) return { reason: `stream_${error.kind}`, ...meta };
  if (error instanceof TransportError) {
    return { reason: `transport_${error.reason}`, ...meta };
  }
  if (error instanceof HarnessError) return { reason: error.code, ...meta };
  if (error instanceof Error) {
    const code = (error as NodeJS.ErrnoException).code;
    if (typeof code === "string" && code.length > 0) return { reason: `os_${code}`, ...meta };
  }
  return meta;
}

/** The error event of a failed run; a provider limit carries its kind and reset time. */
export function failureEvent(sessionId: SessionId, error: unknown, message: string): Event {
  return {
    type: "error",
    sessionId,
    code: error instanceof HarnessError ? error.code : "provider_failed",
    message,
    ...errorReason(error),
    ...(error instanceof LimitError ? { limit: error.limit } : {}),
    ...(error instanceof LimitError && error.resetAt !== undefined
      ? { resetAt: error.resetAt }
      : {}),
  };
}

/** Environment variables the sandbox lets through, read from the sidecar environment. */
export function allowedEnv(allowlist: readonly string[]): Record<string, string> {
  return Object.fromEntries(
    allowlist.flatMap((key) => {
      const value = process.env[key];
      return value === undefined ? [] : [[key, value] as const];
    }),
  );
}
