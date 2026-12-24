import { afterEach, expect, test } from "bun:test";
import { createHash, createPublicKey, verify } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { LoginDraft } from "../../shared/browser-library";
import { LoginItemSchema } from "../../shared/browser-library";
import { generatePassword } from "../../src/browser/logins/generate";
import { importPasswordFile, openLibrary } from "../../src/browser/logins/index";
import { parseTotp, totpCode } from "../../src/browser/logins/totp";
import { WORDS } from "../../src/browser/logins/words";

const temporary: string[] = [];
afterEach(async () => {
  for (const dir of temporary.splice(0)) await rm(dir, { recursive: true, force: true });
});

/** A made-up computer: the key goes to a file and no system program runs. */
async function library() {
  const dir = await mkdtemp(join(tmpdir(), "flt-"));
  temporary.push(dir);
  return openLibrary(dir, {
    home: dir,
    env: { FLECTEN_SECRET_BACKEND: "file" },
    platform: "linux",
    run: async () => {
      throw new Error("no system programs here");
    },
  });
}

const draft = (values: Partial<LoginDraft> = {}): LoginDraft => ({
  title: "Example",
  sites: ["https://www.example.com/sign-in"],
  username: "ada@example.com",
  password: "Tr0ub4dor&3-horse",
  use: "ask",
  ...values,
});

function base32(text: string): string {
  const bits = [...Buffer.from(text)].map((byte) => byte.toString(2).padStart(8, "0")).join("");
  let out = "";
  for (let at = 0; at < bits.length; at += 5)
    out += "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[parseInt(bits.slice(at, at + 5).padEnd(5, "0"), 2)];
  return out;
}

test("one-time codes match the vectors of RFC 6238", () => {
  const times = [59, 1111111109, 1111111111, 1234567890, 2000000000, 20000000000];
  const vectors = {
    SHA1: ["12345678901234567890", "94287082 07081804 14050471 89005924 69279037 65353130"],
    SHA256: [
      "12345678901234567890123456789012",
      "46119246 68084774 67062674 91819424 90698825 77737706",
    ],
    SHA512: [
      "1234567890123456789012345678901234567890123456789012345678901234",
      "90693936 25091201 99943326 93441116 38618901 47863826",
    ],
  } as const;
  for (const [algorithm, [secret, codes]] of Object.entries(vectors)) {
    const totp = parseTotp(
      `otpauth://totp/x?secret=${base32(secret)}&algorithm=${algorithm}&digits=8`,
    );
    expect(times.map((time) => totpCode(totp, time * 1000).value).join(" ")).toBe(codes);
  }
  const plain = parseTotp("gezd gnbv gy3t qojq");
  expect(plain).toEqual({ secret: "GEZDGNBVGY3TQOJQ", algorithm: "SHA1", digits: 6, period: 30 });
  expect(totpCode(plain, 59_000).until).toBe(60_000);
  for (const bad of ["not a key!", "otpauth://hotp/x?secret=GEZDGNBV", ""])
    expect(() => parseTotp(bad)).toThrow("one-time code key");
});

test("passwords and passphrases carry what was asked for", () => {
  expect(WORDS.length).toBeGreaterThan(1500);
  expect(new Set(WORDS).size).toBe(WORDS.length);
  expect(WORDS.length).toBeLessThanOrEqual(2000);
  for (let round = 0; round < 50; round += 1) {
    const password = generatePassword({ length: 8, digits: true, symbols: true, words: false });
    expect(password).toHaveLength(8);
    expect([...password].some((char) => "0123456789".includes(char))).toBe(true);
    expect([...password].some((char) => "!@#$%^&*-_=+?".includes(char))).toBe(true);
  }
  const words = generatePassword({ length: 4, digits: false, symbols: false, words: true });
  expect(words.split("-")).toHaveLength(4);
  expect(words.split("-").every((word) => WORDS.includes(word))).toBe(true);
});

test("items: save, list, reveal, history, policy and merging", async () => {
  const vault = await library();
  const saved = await vault.logins.save(draft({ code: "GEZDGNBVGY3TQOJQ", notes: "note" }));
  expect(LoginItemSchema.parse(saved)).toMatchObject({
    sites: ["example.com"],
    hasPassword: true,
    hasCode: true,
    weak: false,
    reused: false,
  });
  await vault.logins.save(draft({ id: saved.id, password: "second-Passw0rd!" }));
  await expect(vault.logins.save(draft({ id: saved.id, code: "!!" }))).rejects.toThrow();
  expect((await vault.logins.reveal(saved.id, "previous")).value).toBe("Tr0ub4dor&3-horse");
  expect((await vault.logins.reveal(saved.id, "notes")).value).toBe("note");
  await vault.logins.save(draft({ id: saved.id, password: "" }));
  expect((await vault.logins.reveal(saved.id, "password")).value).toBe("second-Passw0rd!");
  expect((await vault.logins.reveal(saved.id, "code")).value).toHaveLength(6);

  // The same site and username from an import is the same login.
  await vault.add({
    cookies: [],
    passwords: [{ site: "example.com", username: "ADA@example.com", password: "password" }],
  });
  await vault.logins.save(draft({ sites: ["other.org"], username: "b", password: "password" }));
  const items = await vault.logins.list();
  expect(items).toHaveLength(2);
  expect(items.every((item) => item.weak && item.reused)).toBe(true);
  expect((await vault.logins.list("OTHER")).map((item) => item.username)).toEqual(["b"]);

  expect(await vault.use("example.com.evil.net")).toEqual([]);
  expect(await vault.use("evilexample.com")).toEqual([]);
  const [usable] = await vault.use("login.example.com");
  expect(usable).toMatchObject({ site: "example.com", password: "password", use: "ask" });
  expect((await vault.logins.list("ada"))[0]?.usedAt).toBeGreaterThan(0);
  expect((await vault.code(saved.id))?.value).toHaveLength(6);

  await vault.logins.save(draft({ id: saved.id, use: "never", password: undefined }));
  expect((await vault.use("example.com"))[0]).not.toHaveProperty("password");
  expect(await vault.code(saved.id)).toBeUndefined();
  expect(await vault.passwordsFor("example.com")).toEqual([]);

  await vault.logins.delete(items.map((item) => item.id));
  expect(await vault.logins.list()).toEqual([]);
});

/** Enough of CBOR to read an attestation object back. */
function decode(data: Buffer, at = 0): [unknown, number] {
  const first = data[at] ?? 0;
  const type = first >> 5;
  let value = first & 31;
  let next = at + 1;
  if (value >= 24) {
    const size = 2 ** (value - 24);
    value = data.readUIntBE(next, size);
    next += size;
  }
  if (type === 0) return [value, next];
  if (type === 1) return [-1 - value, next];
  if (type === 2 || type === 3) {
    const bytes = data.subarray(next, next + value);
    return [type === 3 ? bytes.toString() : bytes, next + value];
  }
  const map = new Map<unknown, unknown>();
  for (let index = 0; index < value; index += 1) {
    const [key, afterKey] = decode(data, next);
    const [entry, afterEntry] = decode(data, afterKey);
    map.set(key, entry);
    next = afterEntry;
  }
  return [map, next];
}

const from = (text: string) => Buffer.from(text, "base64url");
const sha256 = (data: string | Buffer) => createHash("sha256").update(data).digest();

test("passkeys: a site can verify what the vault signs", async () => {
  const vault = await library();
  const origin = "https://login.example.com";
  const options = {
    rp: { id: "example.com", name: "Example" },
    user: { id: "dXNlci0x", name: "ada", displayName: "Ada" },
    challenge: "Y2hhbGxlbmdl",
    pubKeyCredParams: [{ type: "public-key", alg: -7 }],
  };
  const created = await vault.createPasskey(options, origin);
  const response = created.response as Record<string, string>;
  expect(JSON.parse(from(response.clientDataJSON ?? "").toString())).toEqual({
    type: "webauthn.create",
    challenge: options.challenge,
    origin,
    crossOrigin: false,
  });

  const [attestation] = decode(from(response.attestationObject ?? ""));
  const map = attestation as Map<string, unknown>;
  expect([map.get("fmt"), (map.get("attStmt") as Map<string, unknown>).size]).toEqual(["none", 0]);
  const authData = map.get("authData") as Buffer;
  expect(authData.subarray(0, 32)).toEqual(sha256("example.com"));
  expect(authData[32]).toBe(0x5d);
  expect(authData.readUInt32BE(33)).toBe(0);
  const length = authData.readUInt16BE(53);
  expect(authData.subarray(55, 55 + length)).toEqual(from(created.id));
  const [cose] = decode(authData, 55 + length);
  const key = cose as Map<number, unknown>;
  const publicKey = createPublicKey({
    key: from(response.publicKey ?? ""),
    format: "der",
    type: "spki",
  });
  const jwk = publicKey.export({ format: "jwk" });
  expect([key.get(1), key.get(3), key.get(-1)]).toEqual([2, -7, 1]);
  expect((key.get(-2) as Buffer).toString("base64url")).toBe(jwk.x ?? "");
  expect((key.get(-3) as Buffer).toString("base64url")).toBe(jwk.y ?? "");

  // Discoverable: no list of allowed credentials.
  for (const allowCredentials of [undefined, [{ id: created.id }]]) {
    const assertion = await vault.signPasskey(
      { rpId: "example.com", challenge: "bmV4dA", allowCredentials },
      origin,
    );
    const signed = assertion.response as Record<string, string>;
    const data = from(signed.authenticatorData ?? "");
    expect(data[32]).toBe(0x1d);
    expect(signed.userHandle).toBe(options.user.id);
    const payload = Buffer.concat([data, sha256(from(signed.clientDataJSON ?? ""))]);
    expect(verify("sha256", payload, publicKey, from(signed.signature ?? ""))).toBe(true);
  }

  expect((await vault.use("example.com"))[0]?.passkeys).toEqual([
    { rpId: "example.com", userName: "ada" },
  ]);
  await expect(
    vault.createPasskey({ ...options, excludeCredentials: [{ id: created.id }] }, origin),
  ).rejects.toMatchObject({ name: "InvalidStateError" });
  await expect(
    vault.signPasskey({ challenge: "bmV4dA", allowCredentials: [{ id: "b3RoZXI" }] }, origin),
  ).rejects.toMatchObject({ name: "NotAllowedError" });
  await expect(
    vault.createPasskey(
      { ...options, pubKeyCredParams: [{ type: "public-key", alg: -257 }] },
      origin,
    ),
  ).rejects.toMatchObject({ name: "NotSupportedError" });
  for (const [rpId, at] of [
    ["example.com", "https://example.com.evil.net"],
    ["example.com", "http://example.com"],
    ["com", "https://example.com"],
    ["other.org", "https://example.com"],
    ["sub.example.com", "https://example.com"],
  ] as const)
    await expect(vault.signPasskey({ rpId, challenge: "eA" }, at)).rejects.toMatchObject({
      name: "SecurityError",
    });
  await vault.createPasskey({ ...options, rp: { name: "Local" } }, "http://localhost:3000");
});

test("contacts and privacy live in the vault", async () => {
  const vault = await library();
  expect(await vault.privacy.get()).toEqual({
    hideUsernames: true,
    hideEmails: false,
    hideContacts: true,
    historyDays: 90,
  });
  await vault.privacy.save({ ...(await vault.privacy.get()), historyDays: 0 });
  expect((await vault.privacy.get()).historyDays).toBe(0);
  const home = { id: "1", label: "home", fields: { tel: "+1 555 0100" }, emails: [], phones: [] };
  await vault.contacts.save(home);
  await vault.contacts.save({ ...home, fields: { tel: "+1 555 0101" } });
  await expect(vault.contacts.save({ ...home, id: "2", label: "Home" })).rejects.toThrow("label");
  expect((await vault.contacts.list())[0]?.fields.tel).toBe("+1 555 0101");
  await vault.contacts.delete("1");
  expect(await vault.contacts.list()).toEqual([]);
});

test("imports the password files of browsers and password managers", async () => {
  const vault = await library();
  const chrome =
    '\ufeffname,url,username,password,note\r\nOne,https://www.one.test/in,ada,"a,""b""",' +
    '"two\r\nlines"\r\nApp,android://hash@app/,x,y,\r\nEmpty,https://e.test,x,,\r\n';
  expect(await importPasswordFile(vault, chrome)).toEqual({
    sites: 1,
    cookies: 0,
    passwords: 1,
    unreadable: 2,
  });
  const exports = [
    "Title,Url,Username,Password,OTPAuth,Favorite,Notes\n1P,https://two.test,a,p2,otpauth://totp/x?secret=GEZDGNBV,false,n\n",
    "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n" +
      ',,login,BW,,,0,"https://three.test,https://m.three.test",a,p3,GEZDGNBV\n',
    "Title,URL,Username,Password,Notes,OTPAuth\nApple,four.test,a,p4,,steam://nope\n",
  ];
  for (const text of exports) await importPasswordFile(vault, text);
  const items = await vault.logins.list();
  expect(items.map((item) => [item.title, item.sites[0], item.hasCode])).toEqual([
    ["1P", "two.test", true],
    ["Apple", "four.test", false],
    ["BW", "three.test", true],
    ["One", "one.test", false],
  ]);
  expect((await vault.passwordsFor("one.test"))[0]?.password).toBe('a,"b"');
  await expect(importPasswordFile(vault, "title,secret\n1,2\n")).rejects.toThrow("password export");
});
