import {
  createCipheriv,
  createECDH,
  createPrivateKey,
  generateKeyPairSync,
  hkdfSync,
  randomBytes,
  sign,
} from "node:crypto";
import type { RemotePushPayload, RemotePushSubscription } from "../../../shared/remote";
import { registerRedactionSecret } from "../../util/redact";

export interface Vapid {
  publicKey: string;
  privateKey: string;
}

export function generateVapid(): Vapid {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  const der = publicKey.export({ format: "der", type: "spki" });
  return {
    publicKey: der.subarray(-65).toString("base64url"),
    privateKey: privateKey.export({ format: "pem", type: "pkcs8" }).toString(),
  };
}

export function encryptPush(
  plaintext: Buffer,
  keys: RemotePushSubscription["keys"],
  salt = randomBytes(16),
  privateKey?: Buffer,
): Buffer<ArrayBuffer> {
  const sender = createECDH("prime256v1");
  if (privateKey) sender.setPrivateKey(privateKey);
  else sender.generateKeys();
  const publicKey = sender.getPublicKey();
  const client = Buffer.from(keys.p256dh, "base64url");
  const info = Buffer.concat([Buffer.from("WebPush: info\0"), client, publicKey]);
  const ikm = Buffer.from(
    hkdfSync("sha256", sender.computeSecret(client), Buffer.from(keys.auth, "base64url"), info, 32),
  );
  const key = hkdfSync("sha256", ikm, salt, "Content-Encoding: aes128gcm\0", 16);
  const nonce = hkdfSync("sha256", ikm, salt, "Content-Encoding: nonce\0", 12);
  const cipher = createCipheriv("aes-128-gcm", Buffer.from(key), Buffer.from(nonce));
  const header = Buffer.alloc(5);
  header.writeUInt32BE(4096);
  header[4] = publicKey.length;
  return Buffer.concat([
    salt,
    header,
    publicKey,
    cipher.update(plaintext),
    cipher.update(Buffer.of(2)),
    cipher.final(),
    cipher.getAuthTag(),
  ]);
}

function encode(data: unknown): string {
  return Buffer.from(JSON.stringify(data)).toString("base64url");
}

export async function sendPush(
  subscription: RemotePushSubscription,
  payload: RemotePushPayload,
  vapid: Vapid,
  signal: AbortSignal,
): Promise<number> {
  const claims = {
    aud: new URL(subscription.endpoint).origin,
    exp: Math.floor(Date.now() / 1000) + 43200,
    sub: "mailto:noreply@flecten.dev",
  };
  const data = `${encode({ typ: "JWT", alg: "ES256" })}.${encode(claims)}`;
  const signature = sign("sha256", Buffer.from(data), {
    key: createPrivateKey(vapid.privateKey),
    dsaEncoding: "ieee-p1363",
  });
  const jwt = `${data}.${signature.toString("base64url")}`;
  const forget = registerRedactionSecret(jwt);
  try {
    const response = await fetch(subscription.endpoint, {
      method: "POST",
      redirect: "error",
      signal: AbortSignal.any([signal, AbortSignal.timeout(10000)]),
      headers: {
        authorization: `vapid t=${jwt}, k=${vapid.publicKey}`,
        "content-type": "application/octet-stream",
        "content-encoding": "aes128gcm",
        ttl: "86400",
        urgency: "high",
      },
      body: encryptPush(Buffer.from(JSON.stringify(payload)), subscription.keys),
    });
    await response.body?.cancel();
    return response.status;
  } finally {
    forget();
  }
}
