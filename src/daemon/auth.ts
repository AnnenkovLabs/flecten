import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { DAEMON_BEARER_SUBPROTOCOL_PREFIX, DAEMON_HOST } from "../../shared/daemon-protocol.cjs";
import { problem } from "./problem";

/** 256 random bits, new on every daemon start. */
export function createToken(): string {
  return randomBytes(32).toString("hex");
}

function digest(value: string): Buffer {
  return createHash("sha256").update(value, "utf8").digest();
}

/**
 * The token a request offers: the Authorization header, or for a WebSocket upgrade the
 * `flecten.bearer.<token>` subprotocol, which clients that cannot set headers use.
 */
function offeredToken(request: Request): string | undefined {
  const header = request.headers.get("authorization");
  if (header !== null) {
    const space = header.indexOf(" ");
    if (space <= 0 || header.slice(0, space).toLowerCase() !== "bearer") return undefined;
    return header.slice(space + 1).trim();
  }
  if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return undefined;
  for (const offered of (request.headers.get("sec-websocket-protocol") ?? "").split(",")) {
    const name = offered.trim();
    if (name.startsWith(DAEMON_BEARER_SUBPROTOCOL_PREFIX)) {
      return name.slice(DAEMON_BEARER_SUBPROTOCOL_PREFIX.length);
    }
  }
  return undefined;
}

export interface RequestGuard {
  /** A refusal, or null when the request may proceed. */
  check(request: Request): Response | null;
}

/**
 * Every request passes three checks before routing, so an unauthenticated caller learns
 * nothing about routes or state:
 * 1. Host names this loopback listener. A rebound DNS name fails here (421).
 * 2. No Origin header. This API has no browser clients yet, so any page is refused (403).
 * 3. The bearer token matches, compared in constant time over SHA-256 digests (401).
 */
export function createRequestGuard(token: string, port: number): RequestGuard {
  const expected = digest(token);
  const hosts: ReadonlySet<string> = new Set([`${DAEMON_HOST}:${port}`, `localhost:${port}`]);
  return {
    check(request) {
      const host = request.headers.get("host")?.toLowerCase();
      if (host === undefined || !hosts.has(host)) {
        return problem(421, "misdirected_request", "Host header does not name this daemon");
      }
      if (request.headers.has("origin")) {
        return problem(403, "origin_forbidden", "browser origins are not accepted");
      }
      const offered = offeredToken(request);
      if (offered === undefined || !timingSafeEqual(digest(offered), expected)) {
        return problem(401, "unauthenticated", "a valid bearer token is required", {
          "www-authenticate": 'Bearer realm="flectend"',
        });
      }
      return null;
    },
  };
}
