import type { ProviderFailureKind } from "./failover";

export const QUOTA_CODES = new Set([
  "model_quota_exhausted",
  "insufficient_quota",
  "insufficient_credits",
  "quota_exceeded",
  "quota_5h",
  "billing_hard_limit_reached",
  "billing_not_active",
  "payment_required",
  "usage_limit_reached",
  "resource_exhausted",
]);

export const AUTH_CODES = new Set(["authentication_error", "permission_error"]);

export const CONTEXT_CODES = new Set([
  "context_length_exceeded",
  "context_window_exceeded",
  "token_limit_exceeded",
  "max_tokens_exceeded",
  "request_too_large",
  "string_above_max_length",
]);

export const NETWORK_CODES = new Set([
  "ECONNRESET",
  "ETIMEDOUT",
  "ENOTFOUND",
  "EAI_AGAIN",
  "ECONNREFUSED",
  "EPIPE",
]);

export function kindFromProviderCode(
  code: string | undefined,
  fallback: ProviderFailureKind,
): ProviderFailureKind {
  if (!code) return fallback;
  if (CONTEXT_CODES.has(code)) return "context";
  if (QUOTA_CODES.has(code)) return "quota";
  if (AUTH_CODES.has(code)) return "auth";
  return fallback;
}
