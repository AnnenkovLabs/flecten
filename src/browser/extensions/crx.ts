import { createHash, createPublicKey, verify } from "node:crypto";

/** A Chrome extension package (CRX3): a signed header in front of a zip. */

const SIGNED = Buffer.from("CRX3 SignedData\0", "binary");

/** The length-delimited fields of a protobuf message; other kinds are skipped. */
function fields(message: Buffer): { field: number; bytes: Buffer }[] {
  const found: { field: number; bytes: Buffer }[] = [];
  let at = 0;
  const varint = () => {
    let value = 0;
    for (let shift = 1; ; shift *= 128) {
      const byte = message[at++];
      if (byte === undefined) throw new Error("The extension's header is damaged.");
      value += (byte & 127) * shift;
      if (byte < 128) return value;
    }
  };
  while (at < message.length) {
    const tag = varint();
    const wire = tag % 8;
    if (wire === 2) {
      const length = varint();
      found.push({ field: Math.floor(tag / 8), bytes: message.subarray(at, at + length) });
      at += length;
    } else if (wire === 0) varint();
    else if (wire === 1) at += 8;
    else if (wire === 5) at += 4;
    else throw new Error("The extension's header is damaged.");
  }
  return found;
}

/** Chrome writes an id as the hex digits of 16 bytes, with `a` to `p` for `0` to `f`. */
export function chromeId(bytes: Buffer): string {
  return [...bytes.subarray(0, 16).toString("hex")]
    .map((digit) => String.fromCharCode(97 + Number.parseInt(digit, 16)))
    .join("");
}

export interface Crx {
  id: string;
  /** The developer's key (DER), which makes the unpacked copy keep the same id. */
  publicKey: Buffer;
  zip: Buffer;
}

/** Reads the package and proves that the key its id comes from signed exactly these bytes. */
export function readCrx(file: Buffer): Crx {
  if (file.toString("latin1", 0, 4) !== "Cr24" || file.readUInt32LE(4) !== 3)
    throw new Error("This is not a CRX3 extension package.");
  const length = file.readUInt32LE(8);
  const header = fields(file.subarray(12, 12 + length));
  const zip = file.subarray(12 + length);
  const signed = header.find((item) => item.field === 10_000)?.bytes;
  const crxId = signed && fields(signed).find((item) => item.field === 1)?.bytes;
  if (!signed || !crxId || crxId.length !== 16)
    throw new Error("The extension's package names no id.");
  const size = Buffer.alloc(4);
  size.writeUInt32LE(signed.length);
  const message = Buffer.concat([SIGNED, size, signed, zip]);
  // 2 is an RSA proof, 3 an ECDSA one; both are SHA-256.
  for (const proof of header.filter((item) => item.field === 2 || item.field === 3)) {
    const parts = fields(proof.bytes);
    const key = parts.find((item) => item.field === 1)?.bytes;
    const signature = parts.find((item) => item.field === 2)?.bytes;
    if (!key || !signature) continue;
    if (!createHash("sha256").update(key).digest().subarray(0, 16).equals(crxId)) continue;
    const publicKey = createPublicKey({ key, format: "der", type: "spki" });
    if (!verify("sha256", message, publicKey, signature))
      throw new Error("The extension's signature does not match its contents.");
    return { id: chromeId(crxId), publicKey: Buffer.from(key), zip };
  }
  throw new Error("The package is not signed by the key its id comes from.");
}
