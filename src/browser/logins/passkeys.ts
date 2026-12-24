import { createHash, createPrivateKey, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { isIP } from "node:net";
import { z } from "zod";
import { MAIN_PROFILE } from "../../../shared/browser-library";
import { type Cbor, cbor } from "./cbor";
import type { Item, VaultData } from "./data";
import { newItem } from "./items";
import { hostOf } from "./sites";

/** Passkeys kept in the vault: the authenticator side of WebAuthn, ES256 only. */

// Options arrive from the page in the JSON form of WebAuthn, binary values in base64url.
const Bytes = z.string().min(1).max(1_400);
const Allowed = z.array(z.object({ id: Bytes })).max(200);
const CreateSchema = z.object({
  rp: z.object({ id: z.string().max(253).optional(), name: z.string().max(500) }),
  user: z.object({ id: Bytes, name: z.string().max(500), displayName: z.string().max(500) }),
  challenge: Bytes,
  pubKeyCredParams: z.array(z.object({ type: z.string(), alg: z.number() })).max(50),
  excludeCredentials: Allowed.optional(),
});
const GetSchema = z.object({
  rpId: z.string().max(253).optional(),
  challenge: Bytes,
  allowCredentials: Allowed.optional(),
});

const ES256 = -7;
const USER_PRESENT = 0x01;
const USER_VERIFIED = 0x04;
const BACKUP_ELIGIBLE = 0x08;
const BACKED_UP = 0x10;
const HAS_CREDENTIAL = 0x40;
const FLAGS = USER_PRESENT | USER_VERIFIED | BACKUP_ELIGIBLE | BACKED_UP;

const sha256 = (data: string | Buffer) => createHash("sha256").update(data).digest();

/** A site may ask for its own host or a parent of it, never for another site. */
function relyingParty(requested: string | undefined, origin: string) {
  const url = new URL(origin);
  const host = url.hostname;
  const local = host === "localhost" || host.endsWith(".localhost");
  const rpId = requested ?? host;
  // shortcut: "at least two labels" stands in for the public suffix list, so `co.uk` passes.
  const parent = host.endsWith(`.${rpId}`) && rpId.includes(".");
  if (
    url.origin !== origin ||
    !(url.protocol === "https:" || local) ||
    !(rpId === host || parent) ||
    isIP(host)
  )
    throw new DOMException("This page may not use a passkey of that site.", "SecurityError");
  return rpId;
}

const clientData = (type: string, challenge: string, origin: string) =>
  Buffer.from(JSON.stringify({ type, challenge, origin, crossOrigin: false }));

/** Counter 0, as passkeys that sync between devices report. */
const authenticatorData = (rpId: string, flags: number, ...rest: Buffer[]) =>
  Buffer.concat([sha256(rpId), Buffer.from([flags, 0, 0, 0, 0]), ...rest]);

const publicKeyCredential = (id: string, response: Record<string, unknown>) => ({
  id,
  rawId: id,
  type: "public-key" as const,
  authenticatorAttachment: "platform" as const,
  response,
  clientExtensionResults: {},
});

function itemFor(
  data: VaultData,
  rpId: string,
  title: string,
  userName: string,
  profile: string,
): Item {
  const site = hostOf(rpId);
  const wanted = userName.toLowerCase();
  const found = data.items.find(
    (item) =>
      item.sites.includes(site) &&
      item.username.toLowerCase() === wanted &&
      (!item.profile || item.profile === profile),
  );
  if (found) return found;
  const created = newItem({
    title: title || site,
    sites: [site],
    username: userName,
    ...(profile === MAIN_PROFILE ? {} : { profile }),
  });
  data.items.push(created);
  return created;
}

export function createPasskey(
  data: VaultData,
  input: unknown,
  origin: string,
  profile: string = MAIN_PROFILE,
) {
  const options = CreateSchema.parse(input);
  const rpId = relyingParty(options.rp.id, origin);
  const offered = options.pubKeyCredParams;
  if (offered.length > 0 && !offered.some(({ alg }) => alg === ES256))
    throw new DOMException("Only ES256 passkeys can be made.", "NotSupportedError");
  const excluded = new Set(options.excludeCredentials?.map(({ id }) => id));
  const has = data.items.some((item) =>
    item.passkeys.some((key) => key.rpId === rpId && excluded.has(key.credentialId)),
  );
  if (has) throw new DOMException("A passkey for this account exists.", "InvalidStateError");

  const pair = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const { x = "", y = "" } = pair.publicKey.export({ format: "jwk" });
  const id = randomBytes(32);
  const credentialId = id.toString("base64url");
  const item = itemFor(data, rpId, options.rp.name, options.user.name, profile);
  // One passkey per account, as other authenticators keep it.
  for (const other of data.items)
    other.passkeys = other.passkeys.filter(
      (key) => key.rpId !== rpId || key.userHandle !== options.user.id,
    );
  item.passkeys.push({
    credentialId,
    rpId,
    userHandle: options.user.id,
    userName: options.user.name,
    privateKey: pair.privateKey.export({ format: "der", type: "pkcs8" }).toString("base64"),
    createdAt: Date.now(),
  });
  item.changedAt = Date.now();

  const coseKey = cbor(
    new Map<number, number | Buffer>([
      [1, 2],
      [3, ES256],
      [-1, 1],
      [-2, Buffer.from(x, "base64url")],
      [-3, Buffer.from(y, "base64url")],
    ]),
  );
  const authData = authenticatorData(
    rpId,
    FLAGS | HAS_CREDENTIAL,
    Buffer.alloc(16),
    Buffer.from([0, id.length]),
    id,
    coseKey,
  );
  const attestation = cbor(
    new Map<string, Cbor>([
      ["fmt", "none"],
      ["attStmt", new Map()],
      ["authData", authData],
    ]),
  );
  return publicKeyCredential(credentialId, {
    clientDataJSON: clientData("webauthn.create", options.challenge, origin).toString("base64url"),
    attestationObject: attestation.toString("base64url"),
    authenticatorData: authData.toString("base64url"),
    publicKey: pair.publicKey.export({ format: "der", type: "spki" }).toString("base64url"),
    publicKeyAlgorithm: ES256,
    transports: ["internal", "hybrid"],
  });
}

/** `itemId` narrows the choice to one login; without it the one used last signs. */
export function signPasskey(data: VaultData, input: unknown, origin: string, itemId?: string) {
  const options = GetSchema.parse(input);
  const rpId = relyingParty(options.rpId, origin);
  const allowed = new Set(options.allowCredentials?.map(({ id }) => id));
  const [match] = data.items
    .filter((item) => itemId === undefined || item.id === itemId)
    .sort((a, b) => (b.usedAt ?? 0) - (a.usedAt ?? 0))
    .flatMap((item) =>
      item.passkeys
        .filter((key) => key.rpId === rpId)
        // An empty list asks for any passkey of the site, a "discoverable" one.
        .filter((key) => allowed.size === 0 || allowed.has(key.credentialId))
        .map((key) => ({ item, key })),
    );
  if (!match) throw new DOMException("No passkey is saved for this site.", "NotAllowedError");
  const { item, key } = match;
  item.usedAt = Date.now();
  const client = clientData("webauthn.get", options.challenge, origin);
  const authData = authenticatorData(rpId, FLAGS);
  const privateKey = createPrivateKey({
    key: Buffer.from(key.privateKey, "base64"),
    format: "der",
    type: "pkcs8",
  });
  const signature = sign("sha256", Buffer.concat([authData, sha256(client)]), privateKey);
  return publicKeyCredential(key.credentialId, {
    clientDataJSON: client.toString("base64url"),
    authenticatorData: authData.toString("base64url"),
    signature: signature.toString("base64url"),
    userHandle: key.userHandle,
  });
}
