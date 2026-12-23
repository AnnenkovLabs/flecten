import type { ComputerErrorCode } from "../../shared/computers";
import { redact } from "../util/redact";

const BASE_HEADERS = {
  "cache-control": "no-store",
  "x-content-type-options": "nosniff",
} as const;

const TITLES: Readonly<Record<number, string>> = {
  400: "Bad Request",
  401: "Unauthorized",
  403: "Forbidden",
  404: "Not Found",
  405: "Method Not Allowed",
  409: "Conflict",
  413: "Content Too Large",
  429: "Too Many Requests",
  415: "Unsupported Media Type",
  421: "Misdirected Request",
  422: "Unprocessable Content",
  426: "Upgrade Required",
  500: "Internal Server Error",
  502: "Bad Gateway",
  503: "Service Unavailable",
  504: "Gateway Timeout",
};

/** Every `code` a problem response can carry. docs-check compares it with docs/DAEMON.md. */
export const PROBLEM_CODES = [
  "command_refused",
  "command_timeout",
  "internal",
  "project_forbidden",
  "invalid_pairing",
  "invalid_remote",
  "invalid_upload",
  "pair_rate_limited",
  "remote_disabled",
  "too_large",
  "invalid_client",
  "invalid_command",
  "invalid_json",
  "invalid_workspace",
  "method_not_allowed",
  "misdirected_request",
  "not_found",
  "origin_forbidden",
  "runtime_exited",
  "shutting_down",
  "unauthenticated",
  "unsupported_media_type",
  "upgrade_failed",
  "upgrade_required",
  "workspace_conflict",
  "workspace_not_found",
] as const;
export type ProblemCode = (typeof PROBLEM_CODES)[number];

/** What a client concludes on its own about the daemon it talks to; never sent on the wire. */
export type ClientFailure = "http_error" | "invalid_reply" | "protocol_mismatch";

function isProblemCode(code: string): code is ProblemCode {
  return (PROBLEM_CODES as readonly string[]).includes(code);
}

/** A refusal of the daemon itself: an HTTP status and a stable machine-readable code. */
export class DaemonError extends Error {
  readonly status: number;
  readonly code: ProblemCode | ClientFailure;
  /** Why a connection to another computer failed, when that is what was refused. */
  readonly reason: ComputerErrorCode | undefined;

  constructor(
    status: number,
    code: ProblemCode | ClientFailure,
    message: string,
    reason?: ComputerErrorCode,
  ) {
    super(message);
    this.name = "DaemonError";
    this.status = status;
    this.code = code;
    this.reason = reason;
  }
}

export function json(body: unknown, status = 200): Response {
  return rawJson(JSON.stringify(body), status);
}

/** A body that already is one JSON document, such as a response line of a runtime. */
export function rawJson(body: string, status = 200): Response {
  return new Response(body, {
    status,
    headers: { ...BASE_HEADERS, "content-type": "application/json; charset=utf-8" },
  });
}

/** RFC 9457 problem details. Clients branch on `code`, never on the text. */
export function problem(
  status: number,
  code: ProblemCode,
  detail: string,
  headers: Readonly<Record<string, string>> = {},
  reason?: ComputerErrorCode,
): Response {
  const body = {
    type: "about:blank",
    title: TITLES[status] ?? "Error",
    status,
    code,
    detail: redact(detail),
    ...(reason ? { reason } : {}),
  };
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      ...BASE_HEADERS,
      "content-type": "application/problem+json; charset=utf-8",
      ...headers,
    },
  });
}

export function problemOf(error: unknown): Response {
  if (error instanceof DaemonError && isProblemCode(error.code)) {
    return problem(error.status, error.code, error.message, {}, error.reason);
  }
  return problem(500, "internal", error instanceof Error ? error.message : String(error));
}
