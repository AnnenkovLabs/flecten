import {
  InsufficientScopeError,
  RegistrationRejectedError,
  SdkError,
  SdkErrorCode,
  SdkHttpError,
  UnauthorizedError,
} from "@modelcontextprotocol/client";
import type { McpProblem } from "../../shared/mcp";
import { redact, redactKnown } from "../util/redact";
import { isHttpServerConfig, type McpServerConfig } from "./config";

const MAX_DETAIL = 4000;
const MAX_STDERR_TAIL = 2000;

const NETWORK_CODES = new Set([
  "ConnectionRefused",
  "ConnectionClosed",
  "FailedToOpenSocket",
  "ENOTFOUND",
  "EAI_AGAIN",
  "ECONNREFUSED",
  "ECONNRESET",
  "EHOSTUNREACH",
  "ENETUNREACH",
  "ETIMEDOUT",
  "CERT_HAS_EXPIRED",
  "CERT_NOT_YET_VALID",
  "DEPTH_ZERO_SELF_SIGNED_CERT",
  "SELF_SIGNED_CERT_IN_CHAIN",
  "UNABLE_TO_GET_ISSUER_CERT_LOCALLY",
  "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
  "ERR_TLS_CERT_ALTNAME_INVALID",
]);
const NOT_MCP_STATUS = new Set([400, 404, 405, 406, 415]);
/** Only the person can fix these, so a timer would repeat the same answer. */
const NEEDS_PERSON = new Set<McpProblem["kind"]>([
  "sign_in",
  "key_rejected",
  "client_id",
  "runtime_missing",
  "invalid_config",
  "not_mcp",
]);

/** Registering with the sign-in service failed, so a client id has to be entered. */
export class McpClientRegistrationError extends Error {
  constructor(cause: unknown) {
    super(cause instanceof Error ? cause.message : String(cause), { cause });
    this.name = "McpClientRegistrationError";
  }
}

/** The error and everything it was caused by. */
function chain(error: unknown): unknown[] {
  const links: unknown[] = [];
  for (let next = error; next !== undefined && next !== null && links.length < 8; ) {
    links.push(next);
    next = (next as { cause?: unknown }).cause;
  }
  return links;
}

export function mcpRetries(kind: McpProblem["kind"]): boolean {
  return !NEEDS_PERSON.has(kind);
}

/** A saved server whose settings do not pass the schema never gets as far as connecting. */
export function invalidConfigProblem(error: unknown): McpProblem {
  const message = error instanceof Error ? error.message : String(error);
  return { kind: "invalid_config", detail: redact(message).slice(0, MAX_DETAIL) };
}

export function mcpProblem(
  error: unknown,
  context: { config: McpServerConfig; stderr?: string | undefined },
): McpProblem {
  const { config } = context;
  const remote = isHttpServerConfig(config);
  const links = chain(error);
  const codes = links.map((link) => (link as { code?: unknown }).code);
  const status = links.find((link) => link instanceof SdkHttpError)?.status;
  const stderr = remote ? "" : (context.stderr ?? "").trim().slice(-MAX_STDERR_TAIL);
  const message = error instanceof Error ? error.message : String(error);
  const detail = redactKnown(
    // A long message must not push the process's own words out.
    redact(stderr ? `${message.slice(0, MAX_DETAIL - MAX_STDERR_TAIL - 1)}\n${stderr}` : message),
    Object.values(remote ? config.headers : config.env),
  ).slice(0, MAX_DETAIL);
  const is = (kind: McpProblem["kind"]): McpProblem => ({
    kind,
    detail,
    ...(status === undefined ? {} : { status }),
  });

  const keyed =
    remote && Object.keys(config.headers).some((name) => name.toLowerCase() === "authorization");

  if (!remote && codes.includes("ENOENT"))
    return { ...is("runtime_missing"), command: config.command };
  if (links.some((link) => link instanceof InsufficientScopeError)) return is("sign_in");
  if (status === 401 || links.some((link) => link instanceof UnauthorizedError))
    return is(keyed ? "key_rejected" : "sign_in");
  // Some services answer a badly formed key with 400.
  if (status === 403 || (status === 400 && keyed)) return is("key_rejected");
  if (
    links.some(
      (link) =>
        link instanceof McpClientRegistrationError || link instanceof RegistrationRejectedError,
    )
  )
    return is("client_id");
  if (
    codes.some((code) => NETWORK_CODES.has(code as string)) ||
    (remote && links.some((link) => link instanceof TypeError))
  )
    return is("unreachable");
  const sdk = links.filter((link) => link instanceof SdkError).map((link) => link.code);
  if (
    sdk.includes(SdkErrorCode.RequestTimeout) ||
    links.some((link) => (link as { name?: unknown }).name === "TimeoutError")
  )
    return is("timeout");
  if (
    !remote &&
    (codes.includes("EPIPE") ||
      sdk.includes(SdkErrorCode.ConnectionClosed) ||
      sdk.includes(SdkErrorCode.NotConnected) ||
      sdk.includes(SdkErrorCode.SendFailed))
  )
    return is("exited");
  if (
    (status !== undefined && NOT_MCP_STATUS.has(status)) ||
    sdk.includes(SdkErrorCode.InvalidResult) ||
    sdk.includes(SdkErrorCode.ClientHttpUnexpectedContent)
  )
    return is("not_mcp");
  return is("other");
}
