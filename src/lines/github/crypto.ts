import { createPrivateKey, timingSafeEqual } from "node:crypto";

/** Names of the App's secrets in the profile secrets. */
export const KEY = "lines.github.privateKey";
export const HOOK = "lines.github.webhookSecret";
const encoder = new TextEncoder();
const base64url = (bytes: Uint8Array | string) =>
  Buffer.from(typeof bytes === "string" ? encoder.encode(bytes) : bytes).toString("base64url");

/** The App's own token: RS256, valid 9 minutes, `iat` 30 s back for clock drift. */
export async function appJwt(appId: number, pem: string, now = Date.now()) {
  // GitHub issues PKCS#1 keys; WebCrypto imports PKCS#8 only.
  const der = createPrivateKey(pem).export({ format: "der", type: "pkcs8" });
  const key = await crypto.subtle.importKey(
    "pkcs8",
    der,
    { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const iat = Math.floor(now / 1000) - 30;
  const head = base64url(JSON.stringify({ alg: "RS256", typ: "JWT" }));
  const claims = base64url(JSON.stringify({ iat, exp: iat + 540, iss: String(appId) }));
  const signature = await crypto.subtle.sign(
    "RSASSA-PKCS1-v1_5",
    key,
    encoder.encode(`${head}.${claims}`),
  );
  return `${head}.${claims}.${base64url(new Uint8Array(signature))}`;
}

/** `X-Hub-Signature-256` is `sha256=<hex>` of the raw body; checked before anything is parsed. */
export async function validSignature(secret: string, raw: Uint8Array, header: string | null) {
  if (!secret || !header?.startsWith("sha256=")) return false;
  const key = await crypto.subtle.importKey(
    "raw",
    encoder.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const expected = Buffer.from(await crypto.subtle.sign("HMAC", key, raw as BufferSource));
  const given = Buffer.from(header.slice("sha256=".length), "hex");
  return given.length === expected.length && timingSafeEqual(given, expected);
}
