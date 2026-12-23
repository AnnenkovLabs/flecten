import { createHash, createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { z } from "zod";
import { DaemonError } from "../daemon/problem";

// Before a secret goes to an address another computer told, that address shows it knows the hash
// of the secret. ponytail: a relay on the same plain http network can forward the question to the
// real computer; only https ways are safe against that, which TLS already covers.

const LABEL = "flecten-computer-proof-1";
const PROOF_MS = 5_000;
const PER_MINUTE = 60;

export const ProofRequestSchema = z.object({
  deviceId: z.string().min(1).max(64),
  nonce: z.string().min(16).max(128),
});
const Answer = z.object({ proof: z.hex().length(64) });

const sign = (key: Buffer, nonce: string) =>
  createHmac("sha256", key).update(`${LABEL}\n${nonce}`).digest();

/** The answering side: keyed with the stored hash of the device secret, random for a stranger. */
export function prover() {
  const asked = new Map<string, { count: number; until: number }>();
  return (
    devices: readonly { id: string; secretHash: string }[],
    peer: string,
    { deviceId, nonce }: z.infer<typeof ProofRequestSchema>,
  ) => {
    const now = Date.now();
    for (const [key, { until }] of asked) if (until <= now) asked.delete(key);
    const window = asked.get(peer) ?? { count: 0, until: now + 60_000 };
    asked.set(peer, window);
    if (++window.count > PER_MINUTE)
      throw new DaemonError(429, "pair_rate_limited", "too many requests");
    const device = devices.find((item) => item.id === deviceId);
    const key = device ? Buffer.from(device.secretHash, "hex") : randomBytes(32);
    return { proof: sign(key, nonce).toString("hex") };
  };
}

/** The asking side. `secret` is `<deviceId>.<key>` and never leaves this computer here. */
export async function proves(origin: string, secret: string, signal: AbortSignal) {
  const dot = secret.indexOf(".");
  const nonce = randomBytes(32).toString("base64url");
  const response = await fetch(`${origin}/api/proof`, {
    method: "POST",
    headers: { "content-type": "application/json", origin },
    body: JSON.stringify({ deviceId: secret.slice(0, dot), nonce }),
    redirect: "error",
    signal: AbortSignal.any([signal, AbortSignal.timeout(PROOF_MS)]),
  });
  if (!response.ok) return false;
  const answer = Answer.safeParse(await response.json());
  const key = createHash("sha256")
    .update(secret.slice(dot + 1))
    .digest();
  return answer.success && timingSafeEqual(Buffer.from(answer.data.proof, "hex"), sign(key, nonce));
}
