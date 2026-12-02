import { z } from "zod";
import { HarnessError } from "../errors";
import { redact } from "../util/redact";
import type { LimitKind } from "./limit-windows";

/** Operational evidence only. Provider content and request headers never enter this record. */
export const ProviderResponseSchema = z.object({
  protocol: z.string(),
  provider: z.string().optional(),
  model: z.string().optional(),
  attemptId: z.string().optional(),
  requested: z.boolean().optional(),
  status: z.enum(["complete", "failed"]),
  outcome: z.string(),
  requestId: z.string().max(256).optional(),
  originalFinishReason: z.string().max(128).optional(),
  frames: z.number().int().nonnegative(),
  invalidFrames: z.number().int().nonnegative(),
  unsupportedFrames: z.number().int().nonnegative(),
  textBytes: z.number().int().nonnegative(),
  reasoningBytes: z.number().int().nonnegative(),
  toolCalls: z.number().int().nonnegative(),
  usage: z.enum(["reported", "missing"]),
  terminal: z.boolean(),
  durationMs: z.number().nonnegative(),
});

export type ProviderResponse = z.infer<typeof ProviderResponseSchema>;

export class ProviderResponseError extends HarnessError {
  readonly kind: "bad_request" | "network" | "timeout" | "rate_limit" | "server";
  readonly retryable: boolean;
  readonly providerCode: string | undefined;
  readonly status: number | undefined;
  readonly retryAfterMs: number | undefined;
  readonly resetAt: number | undefined;
  readonly limitKind: LimitKind | undefined;

  constructor(
    readonly response: ProviderResponse,
    cause?: unknown,
  ) {
    const causeMessage = cause instanceof Error && cause.message ? cause.message : undefined;
    const message =
      response.outcome === "provider_error" && causeMessage
        ? causeMessage
        : `provider stream contract failed: ${response.outcome}${response.outcome === "incomplete" ? "; missing [DONE]" : ""}`;
    const causeCode =
      cause instanceof HarnessError && cause.code === "context_overflow"
        ? "context_overflow"
        : "provider_failed";
    super(causeCode, message, cause === undefined ? undefined : { cause });
    this.name = "ProviderResponseError";
    const record =
      typeof cause === "object" && cause !== null ? (cause as Record<string, unknown>) : undefined;
    const kind = record?.kind;
    this.kind =
      kind === "network" || kind === "timeout" || kind === "server" || kind === "rate_limit"
        ? kind
        : "bad_request";
    const causeRetryable = record && "retryable" in record ? Boolean(record.retryable) : undefined;
    this.retryable = causeRetryable ?? this.kind !== "bad_request";
    this.providerCode = typeof record?.providerCode === "string" ? record.providerCode : undefined;
    this.status = typeof record?.status === "number" ? record.status : undefined;
    this.retryAfterMs = typeof record?.retryAfterMs === "number" ? record.retryAfterMs : undefined;
    this.resetAt = typeof record?.resetAt === "number" ? record.resetAt : undefined;
    this.limitKind =
      typeof record?.limitKind === "string" ? (record.limitKind as LimitKind) : undefined;
  }
}

export function responseOfError(error: unknown): ProviderResponse | undefined {
  if (typeof error !== "object" || error === null || !("response" in error)) return undefined;
  const parsed = ProviderResponseSchema.safeParse(error.response);
  return parsed.success ? parsed.data : undefined;
}

/** Identifiers are protocol fields, never arbitrary provider text. */
export function responseLabel(value: string | null | undefined): string | undefined {
  if (value === undefined || value === null) return undefined;
  const safe = redact(value);
  return /^[A-Za-z0-9_.:-]{1,128}$/.test(safe) ? safe : "[invalid]";
}
