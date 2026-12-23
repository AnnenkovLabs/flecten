import type { ToolCall, ToolResult } from "../core/types";
import { isObject } from "../util/json";
import { isToolFailureKind, type Tool, ToolFailure, type ToolFailureKind } from "./types";

export const TOOL_RETRY_ATTEMPTS = 3;
export const TOOL_RETRY_MUTATING_ATTEMPTS = 2;
export const TOOL_RETRY_BASE_MS = 50;
export const TOOL_RETRY_MAX_MS = 400;
const JITTER_RATIO = 0.25;

export function toolRetryDelay(attempt: number, random: number = Math.random()): number {
  const exponent = Math.max(0, attempt - 1);
  const base = Math.min(TOOL_RETRY_MAX_MS, TOOL_RETRY_BASE_MS * 2 ** exponent);
  const jitter = base * JITTER_RATIO * Math.min(1, Math.max(0, random));
  return Math.min(TOOL_RETRY_MAX_MS, Math.round(base + jitter));
}

const TRANSIENT_ERROR_CODES = new Set([
  "ECONNRESET",
  "ECONNREFUSED",
  "ECONNABORTED",
  "EPIPE",
  "EAI_AGAIN",
  "ENOTFOUND",
  "EHOSTUNREACH",
  "ENETUNREACH",
]);

export function thrownFailureKind(error: unknown): ToolFailureKind | undefined {
  if (error instanceof ToolFailure) return error.kind;
  if (!(error instanceof Error)) return undefined;
  const code = (error as Error & { code?: unknown }).code;
  return typeof code === "string" && TRANSIENT_ERROR_CODES.has(code) ? "transient" : undefined;
}

export function resultFailureKind(result: ToolResult): ToolFailureKind | undefined {
  if (result.ok || !isObject(result.data)) return undefined;
  const data = result.data;
  if (isToolFailureKind(data.errorKind)) return data.errorKind;
  if (isToolFailureKind(data.kind)) return data.kind;
  if (data.timedOut === true) return "timeout";
  if (data.aborted === true) return "aborted";
  if (data.kind === "sandbox" || data.kind === "approval" || data.kind === "hook") {
    return "permission";
  }
  const status = data.status;
  if (typeof status !== "number") return undefined;
  if (status >= 500 && status <= 599) return "transient";
  if (status >= 400 && status <= 499) return "client";
  return undefined;
}

export function retryAttempts(tool: Tool, call: ToolCall): number {
  if (!tool.mutating) return TOOL_RETRY_ATTEMPTS;
  const key = call.idempotencyKey;
  return typeof key === "string" && key.length > 0 ? TOOL_RETRY_MUTATING_ATTEMPTS : 1;
}

export function waitForRetry(ms: number, signal: AbortSignal): Promise<boolean> {
  if (signal.aborted) return Promise.resolve(false);
  return new Promise((resolve) => {
    const onAbort = () => {
      clearTimeout(timer);
      resolve(false);
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", onAbort);
      resolve(true);
    }, ms);
    signal.addEventListener("abort", onAbort, { once: true });
  });
}

export function abortedResult(result: ToolResult): ToolResult {
  return {
    ok: false,
    output: result.output,
    error: "Tool aborted",
    data: { errorKind: "aborted" },
  };
}
