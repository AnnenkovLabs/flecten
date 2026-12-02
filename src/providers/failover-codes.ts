import type { Message } from "../core/types";
import type { ProviderFailureKind } from "./failover";
import type { ModelRequest } from "./types";

export const QUOTA_CODES = new Set([
  "model_quota_exhausted",
  "insufficient_quota",
  "insufficient_credits",
  "quota_exceeded",
  "quota_5h",
  "billing_error",
  "billing_hard_limit_reached",
  "billing_not_active",
  "payment_required",
  "usage_limit_reached",
  "resource_exhausted",
]);

export const AUTH_CODES = new Set([
  "authentication_error",
  "permission_error",
  "unauthenticated",
  "permission_denied",
]);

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

export function hasRequestImages(request: ModelRequest): boolean {
  return request.messages.some(
    (message) =>
      message.role === "user" &&
      Boolean(message.images?.some((part) => part.mediaType.startsWith("image/"))),
  );
}

/** Replaces inline images with text placeholders when failing over to a text-only model. */
export function stripRequestImages(request: ModelRequest, targetModel: string): ModelRequest {
  let changed = false;
  const messages: Message[] = request.messages.map((message) => {
    if (message.role !== "user" || !message.images?.length) return message;
    const kept = [];
    const notes: string[] = [];
    for (const part of message.images) {
      if (part.mediaType.startsWith("image/")) {
        changed = true;
        const label = part.name ?? "image";
        const ref = part.path ? ` (path: ${part.path})` : "";
        notes.push(
          `[Image "${label}" omitted: fallback model "${targetModel}" does not support image input${ref}]`,
        );
      } else {
        kept.push(part);
      }
    }
    if (notes.length === 0) return message;
    const { images: _old, ...rest } = message;
    const content = [message.content, ...notes].filter((entry) => entry.length > 0).join("\n\n");
    return { ...rest, content, ...(kept.length > 0 ? { images: kept } : {}) };
  });
  return changed ? { ...request, messages } : request;
}

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function numberValue(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

export function messageOf(error: Record<string, unknown>): string {
  return typeof error.message === "string" ? error.message : "provider request failed";
}

export function collectErrorCodes(value: unknown, output: string[], depth = 0): void {
  if (depth > 4) return;
  if (Array.isArray(value)) {
    for (const entry of value) collectErrorCodes(entry, output, depth + 1);
    return;
  }
  if (!isRecord(value)) return;
  for (const key of ["code", "type", "status"]) {
    const entry = value[key];
    if (typeof entry === "string") output.push(entry.toLowerCase());
  }
  for (const key of ["error", "details", "response"]) {
    collectErrorCodes(value[key], output, depth + 1);
  }
}

export function waitWithSignal(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(signal.reason instanceof Error ? signal.reason : new Error("aborted"));
      return;
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", abort);
      resolve();
    }, ms);
    const abort = (): void => {
      clearTimeout(timer);
      reject(signal?.reason instanceof Error ? signal.reason : new Error("aborted"));
    };
    signal?.addEventListener("abort", abort, { once: true });
  });
}
