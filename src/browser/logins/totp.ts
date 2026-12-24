import { createHmac } from "node:crypto";
import { type Totp, TotpSchema } from "./data";

/** One-time codes by RFC 6238. */

const BASE32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const INVALID = "That is not a one-time code key: paste the otpauth:// address or the key shown.";

function base32(text: string): Buffer {
  const bytes: number[] = [];
  let bits = 0;
  let value = 0;
  for (const char of text) {
    const digit = BASE32.indexOf(char);
    if (digit < 0) throw new Error(INVALID);
    value = ((value << 5) | digit) & 0xfff;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((value >> bits) & 255);
    }
  }
  if (bytes.length === 0) throw new Error(INVALID);
  return Buffer.from(bytes);
}

/** Sites show the key in groups and either case; both are tidied away. */
const tidy = (key: string) =>
  key.toUpperCase().replaceAll(" ", "").replaceAll("-", "").replaceAll("=", "");

export function parseTotp(text: string): Totp {
  const input = text.trim();
  let params = new URLSearchParams({ secret: input });
  if (input.toLowerCase().startsWith("otpauth:")) {
    const url = URL.canParse(input) ? new URL(input) : undefined;
    // Counter-based codes need a counter that only the site and one device can share.
    if (url?.host.toLowerCase() !== "totp") throw new Error(INVALID);
    params = url.searchParams;
  }
  const totp = TotpSchema.safeParse({
    secret: tidy(params.get("secret") ?? ""),
    algorithm: (params.get("algorithm") ?? "SHA1").toUpperCase(),
    digits: Number(params.get("digits") ?? 6),
    period: Number(params.get("period") ?? 30),
  });
  if (!totp.success) throw new Error(INVALID);
  base32(totp.data.secret);
  return totp.data;
}

/** The code of this moment, when it changes (epoch milliseconds) and how many seconds one lasts. */
export function totpCode(totp: Totp, at = Date.now()) {
  const step = Math.floor(at / 1000 / totp.period);
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(step));
  const mac = createHmac(totp.algorithm.toLowerCase(), base32(totp.secret))
    .update(counter)
    .digest();
  const offset = mac.readUInt8(mac.length - 1) & 15;
  const number = (mac.readUInt32BE(offset) & 0x7fffffff) % 10 ** totp.digits;
  return {
    value: String(number).padStart(totp.digits, "0"),
    until: (step + 1) * totp.period * 1000,
    period: totp.period,
  };
}
