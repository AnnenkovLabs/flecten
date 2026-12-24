import { createCipheriv, createDecipheriv, randomBytes, scrypt } from "node:crypto";
import { z } from "zod";

/** The encrypted envelope of the vault file. */

const BoxSchema = z.object({ nonce: z.string(), data: z.string(), tag: z.string() });
type Box = z.infer<typeof BoxSchema>;

const HeaderSchema = z.object({
  /** Where the key is. */
  key: z.enum(["keychain", "file", "password"]),
  keyId: z.string(),
  lockAfterMinutes: z.number().int().min(0).max(1440),
  /** The key, wrapped with the person's password. */
  wrap: BoxSchema.extend({ salt: z.string() }).optional(),
});
export type Header = z.infer<typeof HeaderSchema>;

export const EnvelopeSchema = HeaderSchema.extend({ version: z.literal(2), ...BoxSchema.shape });
export type Envelope = z.infer<typeof EnvelopeSchema>;

function encrypt(key: Buffer, plain: Buffer, bound: string): Box {
  const nonce = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", key, nonce);
  cipher.setAAD(Buffer.from(bound));
  const data = Buffer.concat([cipher.update(plain), cipher.final()]);
  return {
    nonce: nonce.toString("base64"),
    data: data.toString("base64"),
    tag: cipher.getAuthTag().toString("base64"),
  };
}

/** `undefined` when the key is wrong or anything was changed. */
function decrypt(key: Buffer, box: Box, bound: string): Buffer | undefined {
  try {
    const decipher = createDecipheriv("aes-256-gcm", key, Buffer.from(box.nonce, "base64"), {
      authTagLength: 16,
    });
    decipher.setAAD(Buffer.from(bound));
    decipher.setAuthTag(Buffer.from(box.tag, "base64"));
    return Buffer.concat([decipher.update(box.data, "base64"), decipher.final()]);
  } catch {
    return undefined;
  }
}

// The header travels in the clear, so it is authenticated together with the data.
const bound = ({ key, keyId, lockAfterMinutes }: Header) =>
  JSON.stringify([key, keyId, lockAfterMinutes]);

export function seal(header: Header, key: Buffer, plain: string): Envelope {
  return { version: 2, ...header, ...encrypt(key, Buffer.from(plain), bound(header)) };
}

export function unseal(envelope: Envelope, key: Buffer): string | undefined {
  return decrypt(key, envelope, bound(envelope))?.toString("utf8");
}

function stretch(password: string, salt: Buffer): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const cost = { N: 2 ** 17, r: 8, p: 1, maxmem: 256 * 1024 * 1024 };
    scrypt(password, salt, 32, cost, (error, key) => (error ? reject(error) : resolve(key)));
  });
}

export async function wrapKey(key: Buffer, password: string): Promise<Header["wrap"]> {
  const salt = randomBytes(16);
  const box = encrypt(await stretch(password, salt), key, "wrap");
  return { salt: salt.toString("base64"), ...box };
}

/** `undefined` for a wrong password. */
export async function unwrapKey(
  wrap: NonNullable<Header["wrap"]>,
  password: string,
): Promise<Buffer | undefined> {
  const stretched = await stretch(password, Buffer.from(wrap.salt, "base64"));
  return decrypt(stretched, wrap, "wrap");
}
