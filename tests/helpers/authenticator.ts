import { createHash, generateKeyPairSync, sign } from "node:crypto";

/** One passkey for tests, answering in the JSON form of WebAuthn as the vault of the core does. */
export function authenticator(rpId: string, userHandle: string) {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const id = Buffer.from("test-credential").toString("base64url");
  const hash = (value: string | Buffer) => createHash("sha256").update(value).digest();
  const present = 0x1d; // user present and verified, backed up
  const data = (flags: number) => Buffer.concat([hash(rpId), Buffer.from([flags, 0, 0, 0, 0])]);
  const client = (type: string, options: unknown, origin: string) =>
    Buffer.from(
      JSON.stringify({ type, challenge: (options as { challenge: string }).challenge, origin }),
    );
  const credential = (response: object, extensions: object) => ({
    id,
    rawId: id,
    type: "public-key",
    authenticatorAttachment: "platform",
    clientExtensionResults: extensions,
    response,
  });
  return {
    create(options: unknown, origin: string): object {
      const authData = data(present);
      return credential(
        {
          clientDataJSON: client("webauthn.create", options, origin).toString("base64url"),
          attestationObject: authData.toString("base64url"),
          authenticatorData: authData.toString("base64url"),
          publicKey: publicKey.export({ format: "der", type: "spki" }).toString("base64url"),
          publicKeyAlgorithm: -7,
          transports: ["internal"],
        },
        { credProps: { rk: true } },
      );
    },
    get(options: unknown, origin: string): object {
      const authData = data(present);
      const clientData = client("webauthn.get", options, origin);
      const signature = sign("sha256", Buffer.concat([authData, hash(clientData)]), privateKey);
      return credential(
        {
          clientDataJSON: clientData.toString("base64url"),
          authenticatorData: authData.toString("base64url"),
          signature: signature.toString("base64url"),
          userHandle: Buffer.from(userHandle).toString("base64url"),
        },
        {},
      );
    },
  };
}
