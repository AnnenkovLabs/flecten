import { BlockList, isIP } from "node:net";
import { hostname } from "node:os";
import type { ComputerErrorCode } from "../../shared/computers";
import { REMOTE_COOKIE, RemoteSessionSchema } from "../../shared/remote";
import { DaemonError } from "../daemon/problem";
import { ProblemSchema } from "../daemon/schema";
import { redact } from "../util/redact";

export const PEER_TIMEOUT_MS = 15_000;

export const refusal = (reason: ComputerErrorCode, message: string) =>
  new DaemonError(409, "command_refused", message, reason);

export const loopback = new BlockList();
loopback.addSubnet("127.0.0.0", 8);
loopback.addAddress("::1", "ipv6");

export const privateNetworks = new BlockList();
for (const [network, prefix] of [
  ["10.0.0.0", 8],
  ["172.16.0.0", 12],
  ["192.168.0.0", 16],
  ["169.254.0.0", 16],
  ["100.64.0.0", 10],
] as const)
  privateNetworks.addSubnet(network, prefix);
privateNetworks.addSubnet("fc00::", 7, "ipv6");
privateNetworks.addSubnet("fe80::", 10, "ipv6");

/** An origin, or a whole pairing link. Plain http is accepted only inside a local network. */
export function peerAddress(input: string) {
  const bad = () => refusal("bad_address", "Use the https address, or one of the local network.");
  const url = URL.parse(input.trim());
  if (!url || (url.protocol !== "https:" && url.protocol !== "http:")) throw bad();
  const host = url.hostname.startsWith("[") ? url.hostname.slice(1, -1) : url.hostname;
  const family = isIP(host) === 6 ? "ipv6" : "ipv4";
  const near = host === "localhost" || (isIP(host) > 0 && loopback.check(host, family));
  const inside = isIP(host)
    ? privateNetworks.check(host, family)
    : host.endsWith(".local") || !host.includes(".");
  const secure = url.protocol === "https:" || near;
  if (!secure && !inside) throw bad();
  return {
    origin: url.origin,
    host: url.host,
    name: host,
    secure,
    code: new URLSearchParams(url.hash.slice(1)).get("code"),
  };
}

export function deviceHeaders(origin: string, secret: string) {
  return { cookie: `${REMOTE_COOKIE}=${secret}`, origin };
}

/** Codes of a failed certificate check, as fetch reports them. */
const TLS_FAILURES: ReadonlySet<string> = new Set([
  "DEPTH_ZERO_SELF_SIGNED_CERT",
  "SELF_SIGNED_CERT_IN_CHAIN",
  "CERT_HAS_EXPIRED",
  "CERT_NOT_YET_VALID",
  "CERT_REVOKED",
  "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
  "UNABLE_TO_GET_ISSUER_CERT_LOCALLY",
  "HOSTNAME_MISMATCH",
]);

export function unreachable(error: unknown, message: string) {
  const code = (error as { code?: unknown } | undefined)?.code;
  const tls = typeof code === "string" && (TLS_FAILURES.has(code) || code.startsWith("ERR_TLS"));
  return refusal(tls ? "tls" : "unreachable", message);
}

/** Trades a pairing code for the secret of a new computer device: `<deviceId>.<key>`. */
export async function exchangeCode(origin: string, code: string, signal?: AbortSignal) {
  const timeout = AbortSignal.timeout(PEER_TIMEOUT_MS);
  const response = await fetch(`${origin}/api/pair`, {
    method: "POST",
    headers: { "content-type": "application/json", origin },
    body: JSON.stringify({
      code,
      label: hostname().slice(0, 80) || "Computer",
      kind: "computer",
    }),
    redirect: "error",
    signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
  }).catch((error: unknown) => {
    throw unreachable(error, "The server cannot be reached.");
  });
  if (!response.ok) {
    const problem = ProblemSchema.safeParse(await response.json().catch(() => undefined));
    // Anything that is not a Flecten problem answer comes from another or an older server.
    if (!problem.success) throw refusal("version", "This is not a compatible Flecten server.");
    if (problem.data.code === "invalid_pairing")
      throw refusal("bad_code", "The server did not accept the pairing code.");
    throw refusal("refused", redact(problem.data.detail));
  }
  const secret = response.headers
    .getSetCookie()
    .map((cookie) => cookie.split(";")[0] ?? "")
    .find((cookie) => cookie.startsWith(`${REMOTE_COOKIE}=`))
    ?.slice(REMOTE_COOKIE.length + 1);
  const dot = secret?.indexOf(".") ?? -1;
  if (!secret || dot < 1) throw refusal("version", "The server sent no device secret.");
  return { deviceId: secret.slice(0, dot), secret };
}

/**
 * Pairs, then makes sure the address leads to a computer not yet connected: not this one and not
 * one that is online already. The device just made there is removed again when it does.
 */
export async function pairAt(
  origin: string,
  code: string,
  taken: { own: string; others: readonly string[] },
  signal: AbortSignal,
) {
  const device = await exchangeCode(origin, code, signal);
  try {
    const response = await fetch(`${origin}/api/session`, {
      headers: deviceHeaders(origin, device.secret),
      redirect: "error",
      signal: AbortSignal.any([signal, AbortSignal.timeout(PEER_TIMEOUT_MS)]),
    }).catch((error: unknown) => {
      throw unreachable(error, "The computer cannot be reached.");
    });
    if (!response.ok) throw refusal("refused", `The computer answered ${response.status}.`);
    const { daemon } = RemoteSessionSchema.parse(await response.json());
    if (daemon.epoch === taken.own)
      throw refusal("self", "This address leads back to this computer.");
    if (taken.others.includes(daemon.epoch))
      throw refusal("known", "This computer is already in the list.");
  } catch (error) {
    await revokeDevice(origin, device.deviceId, device.secret);
    throw error;
  }
  return device;
}

/** Best effort: the other side drops the device whose secret this is. */
export async function revokeDevice(origin: string, deviceId: string, secret: string) {
  await fetch(`${origin}/api/devices/${encodeURIComponent(deviceId)}`, {
    method: "DELETE",
    headers: deviceHeaders(origin, secret),
    redirect: "error",
    signal: AbortSignal.timeout(5_000),
  }).catch(() => undefined);
}
