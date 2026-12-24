import { createDecipheriv, createHash, createHmac, pbkdf2Sync } from "node:crypto";

// The encryption of Firefox (NSS): DER structures around AES-256 or the older triple DES.

const OID = {
  pbes2: "2a864886f70d01050d",
  sha1TripleDes: "2a864886f70d010c050103",
  tripleDes: "2a864886f70d0307",
  aes256: "60864801650304012a",
};

interface Der {
  /** Contents of the element. */
  body: Buffer;
  /** The element with its tag and length. */
  raw: Buffer;
}

function elements(data: Buffer): Der[] {
  const found: Der[] = [];
  for (let at = 0; at < data.length; ) {
    let length = data.readUInt8(at + 1);
    let start = at + 2;
    if (length > 127) {
      const size = length - 128;
      length = data.readUIntBE(start, size);
      start += size;
    }
    const end = start + length;
    if (end > data.length) throw new Error("Truncated DER");
    found.push({ body: data.subarray(start, end), raw: data.subarray(at, end) });
    at = end;
  }
  return found;
}

/** The first `count` elements inside one element. */
function parts(element: Der | undefined, count: number): Der[] {
  const found = element ? elements(element.body) : [];
  if (found.length < count) throw new Error("Unexpected DER structure");
  return found;
}

function decipher(cipher: "aes-256-cbc" | "des-ede3-cbc", key: Buffer, iv: Buffer, data: Buffer) {
  const open = createDecipheriv(cipher, key, iv);
  return Buffer.concat([open.update(data), open.final()]);
}

/** Opens a password-protected value of `key4.db`. */
export function openProtected(blob: Buffer, globalSalt: Buffer, password: string): Buffer {
  const [outer, data] = parts(elements(blob)[0], 2) as [Der, Der];
  const [algorithm, params] = parts(outer, 2) as [Der, Der];
  const secret = createHash("sha1").update(globalSalt).update(password).digest();
  const oid = algorithm.body.toString("hex");

  if (oid === OID.pbes2) {
    const [kdf, scheme] = parts(params, 2) as [Der, Der];
    const [salt, rounds] = parts(parts(kdf, 2)[1], 2) as [Der, Der];
    const iterations = rounds.body.readUIntBE(0, rounds.body.length);
    if (iterations > 10_000_000) throw new Error("Unreasonable iteration count");
    const iv = parts(scheme, 2)[1] as Der;
    // NSS stores 14 bytes and uses them with their DER header as the 16-byte IV.
    const vector = iv.body.length === 14 ? iv.raw : iv.body;
    const key = pbkdf2Sync(secret, salt.body, iterations, 32, "sha256");
    return decipher("aes-256-cbc", key, vector, data.body);
  }

  if (oid === OID.sha1TripleDes) {
    const salt = parts(params, 1)[0]?.body as Buffer;
    const padded = Buffer.alloc(20);
    salt.copy(padded);
    const chained = createHash("sha1").update(secret).update(salt).digest();
    const mac = (...input: Buffer[]) =>
      createHmac("sha1", chained).update(Buffer.concat(input)).digest();
    const stream = Buffer.concat([mac(padded, salt), mac(mac(padded), salt)]);
    return decipher("des-ede3-cbc", stream.subarray(0, 24), stream.subarray(-8), data.body);
  }

  throw new Error("Unknown protection of the key database");
}

/** Opens one username or password of `logins.json` with whichever master key fits. */
export function openField(value: string, keys: readonly Buffer[]): Buffer[] {
  const [, algorithm, data] = parts(elements(Buffer.from(value, "base64"))[0], 3) as Der[];
  const [oid, iv] = parts(algorithm, 2) as [Der, Der];
  const cipher =
    oid.body.toString("hex") === OID.aes256
      ? ("aes-256-cbc" as const)
      : oid.body.toString("hex") === OID.tripleDes
        ? ("des-ede3-cbc" as const)
        : undefined;
  if (!cipher || !data) return [];
  const length = cipher === "aes-256-cbc" ? 32 : 24;
  return keys.flatMap((key) => {
    if (key.length < length) return [];
    try {
      return [decipher(cipher, key.subarray(0, length), iv.body, data.body)];
    } catch {
      return [];
    }
  });
}
