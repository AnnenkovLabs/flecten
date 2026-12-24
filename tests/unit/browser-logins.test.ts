import { Database } from "bun:sqlite";
import { afterEach, expect, test } from "bun:test";
import { createCipheriv, createHash, createHmac, pbkdf2Sync } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { Host } from "../../src/browser/logins/host";
import {
  importLogins,
  loginSites,
  loginSources,
  openLibrary,
} from "../../src/browser/logins/index";

const temporary: string[] = [];
const open: Database[] = [];
afterEach(async () => {
  for (const db of open.splice(0)) db.close();
  for (const dir of temporary.splice(0)) await rm(dir, { recursive: true, force: true });
});

const signal = new AbortController().signal;
const future = Math.floor(Date.now() / 1000) + 86_400;
const chromeTime = (seconds: number) => (seconds + 11_644_473_600) * 1e6;

async function fakeHost(platform: NodeJS.Platform, run: Host["run"] = async () => undefined) {
  const home = await mkdtemp(join(tmpdir(), "flt-"));
  temporary.push(home);
  return { home, env: {}, platform, run } satisfies Host;
}

/** The vault of the made-up computer keeps its key in a file, never in a real keychain. */
const vaultOf = (host: Host) =>
  openLibrary(join(host.home, "vault"), {
    ...host,
    env: { FLECTEN_SECRET_BACKEND: "file" },
    run: async () => {
      throw new Error("no system programs here");
    },
  });

async function put(path: string, content: string) {
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, content);
}

/** Left open in WAL mode, so the rows exist only in the `-wal` file, as in a running browser. */
async function database(path: string, statements: [string, ...unknown[]][]) {
  await mkdir(dirname(path), { recursive: true });
  const db = new Database(path);
  open.push(db);
  db.run("PRAGMA journal_mode = WAL");
  db.run("PRAGMA wal_autocheckpoint = 0");
  for (const [sql, ...values] of statements) db.run(sql, values as never);
}

const cbc = (version: string, secret: string, rounds: number, plain: Buffer) => {
  const key = pbkdf2Sync(secret, "saltysalt", rounds, 16, "sha1");
  const cipher = createCipheriv("aes-128-cbc", key, Buffer.alloc(16, " "));
  return Buffer.concat([Buffer.from(version), cipher.update(plain), cipher.final()]);
};
const gcm = (version: string, key: Buffer, plain: Buffer) => {
  const nonce = Buffer.alloc(12, 7);
  const cipher = createCipheriv("aes-256-gcm", key, nonce);
  const body = Buffer.concat([cipher.update(plain), cipher.final()]);
  return Buffer.concat([Buffer.from(version), nonce, body, cipher.getAuthTag()]);
};
const hashed = (host: string, value: string) =>
  Buffer.concat([createHash("sha256").update(host).digest(), Buffer.from(value)]);

interface ChromeCookie {
  host: string;
  name: string;
  value: Buffer;
  expires?: number;
  partition?: string;
}

async function chromeProfile(
  root: string,
  cookies: ChromeCookie[],
  passwords: [url: string, username: string, value: Buffer][] = [],
  osCrypt: Record<string, string> = {},
) {
  await put(
    join(root, "Local State"),
    JSON.stringify({
      profile: { info_cache: { Default: { name: "Work" } } },
      os_crypt: osCrypt,
    }),
  );
  await database(join(root, "Default/Network/Cookies"), [
    ["CREATE TABLE meta (key TEXT, value TEXT)"],
    ["INSERT INTO meta VALUES ('version', '24')"],
    [
      "CREATE TABLE cookies (host_key TEXT, top_frame_site_key TEXT, name TEXT, value TEXT," +
        " encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER," +
        " is_httponly INTEGER, has_expires INTEGER, samesite INTEGER)",
    ],
    ...cookies.map((cookie): [string, ...unknown[]] => [
      "INSERT INTO cookies VALUES (?, ?, ?, '', ?, '/', ?, 1, 1, ?, -1)",
      cookie.host,
      cookie.partition ?? "",
      cookie.name,
      cookie.value,
      cookie.expires === -1 ? 0 : chromeTime(cookie.expires ?? future),
      cookie.expires === -1 ? 0 : 1,
    ]),
  ]);
  await database(join(root, "Default/Login Data"), [
    [
      "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB," +
        " blacklisted_by_user INTEGER)",
    ],
    ...passwords.map(([url, username, value]): [string, ...unknown[]] => [
      "INSERT INTO logins VALUES (?, ?, ?, 0)",
      url,
      username,
      value,
    ]),
  ]);
}

test("Chrome on Linux: lists profiles, counts without keys, imports chosen sites", async () => {
  const commands: string[][] = [];
  const host = await fakeHost("linux", async (command, args) => {
    commands.push([command, ...args]);
    return command === "secret-tool" ? "keyring-secret\n" : undefined;
  });
  const v10 = (domain: string, value: string) => cbc("v10", "peanuts", 1, hashed(domain, value));
  await chromeProfile(
    join(host.home, ".config/google-chrome"),
    [
      { host: ".example.com", name: "sid", value: v10(".example.com", "one") },
      {
        host: "app.example.com",
        name: "token",
        value: cbc("v11", "keyring-secret", 1, hashed("app.example.com", "two")),
        expires: -1,
      },
      { host: ".example.com", name: "old", value: v10(".example.com", "x"), expires: 1000 },
      {
        host: ".example.com",
        name: "part",
        value: v10(".example.com", "x"),
        partition: "https://a.b",
      },
      { host: ".example.com", name: "moved", value: v10("other.example", "x") },
      { host: ".other.org", name: "sid", value: v10(".other.org", "three") },
    ],
    [["https://www.example.com/login", "ada", cbc("v10", "peanuts", 1, Buffer.from("pw"))]],
  );

  const sources = await loginSources(host);
  expect(sources).toEqual([
    {
      id: "chrome:0:Default",
      browser: "Google Chrome",
      profile: "Work",
      usedAt: expect.any(Number),
      cookies: "ready",
      passwords: "ready",
    },
  ]);
  expect(await loginSites("chrome:0:Default", signal, host)).toEqual([
    { site: "example.com", cookies: 3, passwords: 1 },
    { site: "other.org", cookies: 1, passwords: 0 },
  ]);
  expect(commands).toEqual([]);

  const vault = vaultOf(host);
  const result = await importLogins(
    vault,
    "chrome:0:Default",
    ["example.com"],
    ["cookies", "passwords"],
    signal,
    host,
  );
  // `moved` carries the hash of another host.
  expect(result).toEqual({ sites: 1, cookies: 2, passwords: 1, unreadable: 1 });
  const { cookies } = await vault.storageState();
  expect(cookies.map((cookie) => [cookie.domain, cookie.value, cookie.expires])).toEqual([
    [".example.com", "one", future],
    ["app.example.com", "two", -1],
  ]);
  expect(await vault.passwordsFor("www.app.example.com")).toEqual([
    { site: "example.com", username: "ada", password: "pw" },
  ]);
  expect(commands.map(([command]) => command)).toEqual(["secret-tool"]);
});

test("Chrome on macOS takes the key from the keychain", async () => {
  const host = await fakeHost("darwin", async (command, args) =>
    command === "security" && args.includes("Chrome Safe Storage") ? "mac-secret\n" : undefined,
  );
  await chromeProfile(join(host.home, "Library/Application Support/Google/Chrome"), [
    {
      host: "site.test",
      name: "a",
      value: cbc("v10", "mac-secret", 1003, hashed("site.test", "v")),
    },
  ]);
  const vault = vaultOf(host);
  await importLogins(vault, "chrome:0:Default", ["site.test"], ["cookies"], signal, host);
  expect((await vault.storageState()).cookies[0]?.value).toBe("v");
});

test("Chrome on Windows: DPAPI key works, app-bound entries stay unread", async () => {
  const key = Buffer.alloc(32, 3);
  const inputs: string[] = [];
  const host = await fakeHost("win32", async (_command, _args, options) => {
    inputs.push(options.input?.trim() ?? "");
    return `${key.toString("base64")}\r\n`;
  });
  await chromeProfile(
    join(host.home, "AppData/Local/Google/Chrome/User Data"),
    [
      { host: "site.test", name: "a", value: gcm("v10", key, hashed("site.test", "v")) },
      { host: "site.test", name: "b", value: gcm("v20", key, hashed("site.test", "w")) },
    ],
    [],
    {
      encrypted_key: Buffer.from("DPAPIwrapped").toString("base64"),
      app_bound_encrypted_key: "APPB",
    },
  );
  expect((await loginSources(host))[0]).toMatchObject({ cookies: "blocked" });
  const vault = vaultOf(host);
  expect(
    await importLogins(vault, "chrome:0:Default", ["site.test"], ["cookies"], signal, host),
  ).toEqual({ sites: 1, cookies: 1, passwords: 0, unreadable: 1 });
  expect(inputs).toEqual([Buffer.from("wrapped").toString("base64")]);
});

// The encrypting side of Firefox (NSS).

function der(tag: number, ...contents: Buffer[]): Buffer {
  const body = Buffer.concat(contents);
  const head =
    body.length < 128 ? [tag, body.length] : [tag, 0x82, body.length >> 8, body.length & 255];
  return Buffer.concat([Buffer.from(head), body]);
}
const seq = (...contents: Buffer[]) => der(0x30, ...contents);
const octets = (value: Buffer) => der(0x04, value);
const oid = (hex: string) => der(0x06, Buffer.from(hex, "hex"));
const int = (value: number) => der(0x02, Buffer.from([value]));
const encrypt = (name: "aes-256-cbc" | "des-ede3-cbc", key: Buffer, iv: Buffer, plain: Buffer) => {
  const cipher = createCipheriv(name, key, iv);
  return Buffer.concat([cipher.update(plain), cipher.final()]);
};
const salt = Buffer.alloc(20, 1);

function pbes2(plain: Buffer, password = ""): Buffer {
  const secret = createHash("sha1").update(salt).update(password).digest();
  const entry = Buffer.alloc(32, 2);
  const iv = Buffer.alloc(14, 3);
  const key = pbkdf2Sync(secret, entry, 1, 32, "sha256");
  const data = encrypt("aes-256-cbc", key, octets(iv), plain);
  return seq(
    seq(
      oid("2a864886f70d01050d"),
      seq(
        seq(
          oid("2a864886f70d01050c"),
          seq(octets(entry), int(1), int(32), seq(oid("2a864886f70d0209"))),
        ),
        seq(oid("60864801650304012a"), octets(iv)),
      ),
    ),
    octets(data),
  );
}

function tripleDes(plain: Buffer): Buffer {
  const entry = Buffer.alloc(20, 4);
  const chained = createHash("sha1")
    .update(createHash("sha1").update(salt).digest())
    .update(entry)
    .digest();
  const mac = (...input: Buffer[]) =>
    createHmac("sha1", chained).update(Buffer.concat(input)).digest();
  const stream = Buffer.concat([mac(entry, entry), mac(mac(entry), entry)]);
  const data = encrypt("des-ede3-cbc", stream.subarray(0, 24), stream.subarray(-8), plain);
  return seq(seq(oid("2a864886f70d010c050103"), seq(octets(entry), int(1))), octets(data));
}

function field(master: Buffer, text: string, aes: boolean): string {
  const iv = Buffer.alloc(aes ? 16 : 8, 5);
  const data = aes
    ? encrypt("aes-256-cbc", master, iv, Buffer.from(text))
    : encrypt("des-ede3-cbc", master.subarray(0, 24), iv, Buffer.from(text));
  const algorithm = oid(aes ? "60864801650304012a" : "2a864886f70d0307");
  return seq(octets(Buffer.alloc(16)), seq(algorithm, octets(iv)), octets(data)).toString("base64");
}

async function firefoxProfile(host: Host, protect: (plain: Buffer) => Buffer, aes: boolean) {
  const root = join(host.home, ".mozilla/firefox");
  const dir = join(root, "abc.default");
  await put(
    join(root, "profiles.ini"),
    "[Install1]\nDefault=abc.default\n\n[Profile0]\nName=default\nIsRelative=1\nPath=abc.default\n",
  );
  const master = Buffer.alloc(aes ? 32 : 24, 9);
  await database(join(dir, "key4.db"), [
    ["CREATE TABLE metaData (id TEXT, item1 BLOB, item2 BLOB)"],
    [
      "INSERT INTO metaData VALUES ('password', ?, ?)",
      salt,
      protect(Buffer.from("password-check\x02\x02")),
    ],
    ["CREATE TABLE nssPrivate (a11 BLOB, a102 BLOB)"],
    [
      "INSERT INTO nssPrivate VALUES (?, ?)",
      protect(master),
      Buffer.from("f8000000000000000000000000000001", "hex"),
    ],
  ]);
  await put(
    join(dir, "logins.json"),
    JSON.stringify({
      logins: [
        {
          hostname: "https://fox.example",
          encryptedUsername: field(master, "ada", aes),
          encryptedPassword: field(master, "pw", aes),
        },
      ],
    }),
  );
  await database(join(dir, "cookies.sqlite"), [
    ["PRAGMA user_version = 16"],
    [
      "CREATE TABLE moz_cookies (originAttributes TEXT, name TEXT, value TEXT, host TEXT," +
        " path TEXT, expiry INTEGER, isSecure INTEGER, isHttpOnly INTEGER, sameSite INTEGER)",
    ],
    ...[
      ["", "sid", "own"],
      ["^userContextId=2", "sid", "container"],
      ["^partitionKey=%28https%2Ca.b%29", "part", "x"],
    ].map(([origin, name, value]): [string, ...unknown[]] => [
      "INSERT INTO moz_cookies VALUES (?, ?, ?, '.fox.example', '/', ?, 0, 0, 0)",
      origin,
      name,
      value,
      future * 1000,
    ]),
  ]);
}

for (const [name, protect, aes] of [
  ["AES", pbes2, true],
  ["triple DES", tripleDes, false],
] as const) {
  test(`Firefox with ${name}: imports cookies and passwords`, async () => {
    const host = await fakeHost("linux");
    await firefoxProfile(host, protect, aes);
    const vault = vaultOf(host);
    expect((await loginSources(host))[0]?.id).toBe("firefox:0:abc.default");
    const result = await importLogins(
      vault,
      "firefox:0:abc.default",
      ["fox.example"],
      ["cookies", "passwords"],
      signal,
      host,
    );
    expect(result).toEqual({ sites: 1, cookies: 2, passwords: 1, unreadable: 0 });
    // The default container wins; insecure `None` would make a browser refuse every cookie.
    expect((await vault.storageState()).cookies).toMatchObject([
      { value: "own", expires: future, sameSite: "Lax" },
    ]);
    expect(await vault.passwordsFor("fox.example")).toEqual([
      { site: "fox.example", username: "ada", password: "pw" },
    ]);
  });
}

test("Firefox with a primary password counts passwords as unreadable", async () => {
  const host = await fakeHost("linux");
  await firefoxProfile(host, (plain) => pbes2(plain, "primary"), true);
  const vault = vaultOf(host);
  expect(
    await importLogins(
      vault,
      "firefox:0:abc.default",
      ["fox.example"],
      ["passwords"],
      signal,
      host,
    ),
  ).toEqual({ sites: 0, cookies: 0, passwords: 0, unreadable: 1 });
});
