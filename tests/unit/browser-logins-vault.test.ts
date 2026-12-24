import { afterEach, expect, setSystemTime, test } from "bun:test";
import { mkdtemp, readdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Host } from "../../src/browser/logins/host";
import { openLibrary, VaultLockedError } from "../../src/browser/logins/index";
import type { StorageState, StoredCookie } from "../../src/browser/types";

const temporary: string[] = [];
afterEach(async () => {
  setSystemTime();
  for (const dir of temporary.splice(0)) await rm(dir, { recursive: true, force: true });
});
async function folder() {
  const dir = await mkdtemp(join(tmpdir(), "flt-"));
  temporary.push(dir);
  return dir;
}

/** A keychain in memory that answers like secret-tool, `security` and DPAPI. */
function computer(platform: NodeJS.Platform, broken = false) {
  const entries = new Map<string, string>();
  const argumentsSeen: string[] = [];
  const host: Host = {
    home: "/nowhere",
    env: {},
    platform,
    run: async (command, args, { input = "" }) => {
      argumentsSeen.push(...args);
      if (broken) return undefined;
      const after = (flag: string, from = args) => from[from.indexOf(flag) + 1] ?? "";
      if (command === "secret-tool") {
        const account = after("account");
        if (args[0] === "store") entries.set(account, input);
        if (args[0] === "clear") entries.delete(account);
        return args[0] === "lookup" ? entries.get(account) : "";
      }
      if (command === "security" && args[0] === "-i") {
        const words = input.trim().split(" ");
        const unquoted = (flag: string) => after(flag, words).replaceAll('"', "");
        entries.set(unquoted("-a"), Buffer.from(unquoted("-X"), "hex").toString());
        return "";
      }
      if (command === "security") {
        const account = after("-a");
        if (args[0] === "delete-generic-password") entries.delete(account);
        return entries.has(account) ? `${entries.get(account)}\n` : undefined;
      }
      // DPAPI: protecting reverses the bytes, so the file never holds the key itself.
      return `${Buffer.from(input.trim(), "base64").reverse().toString("base64")}\r\n`;
    },
  };
  return { host, entries, argumentsSeen };
}

const cookie = (name: string, value: string, domain = ".example.com"): StoredCookie => ({
  name,
  value,
  domain,
  path: "/",
  expires: -1,
  httpOnly: true,
  secure: true,
  sameSite: "Lax",
});
const state = (cookies: StoredCookie[], local: Record<string, string> = {}): StorageState => ({
  cookies,
  origins: Object.keys(local).length
    ? [
        {
          origin: "https://example.com",
          localStorage: Object.entries(local).map(([name, value]) => ({ name, value })),
        },
      ]
    : [],
});
const login = { site: "example.com", username: "ada", password: "synthetic-secret-1" };

for (const platform of ["linux", "darwin", "win32"] as const) {
  test(`${platform}: the file is encrypted, its key goes to the system, not to arguments`, async () => {
    const dir = await folder();
    const { host, entries, argumentsSeen } = computer(platform);
    const vault = openLibrary(dir, host);
    await vault.add({ cookies: [cookie("sid", "synthetic-cookie")], passwords: [login] });
    expect((await vault.state()).key).toBe("keychain");

    const file = await readFile(join(dir, "logins.json"), "utf8");
    for (const secret of ["synthetic", "example.com", "ada"]) expect(file).not.toContain(secret);
    if (platform !== "win32") {
      expect(entries.size).toBe(1);
      for (const key of entries.values())
        expect(argumentsSeen.some((argument) => argument.includes(key))).toBe(false);
    }
    expect((await readdir(dir)).some((name) => name.endsWith(".key"))).toBe(false);
    if (process.platform !== "win32")
      expect((await stat(join(dir, "logins.json"))).mode & 0o777).toBe(0o600);
    // Another runtime reads it, and each write uses a fresh nonce.
    const other = openLibrary(dir, host);
    expect(await other.passwordsFor("example.com")).toEqual([login]);
    const nonce = JSON.parse(file).nonce;
    await other.markOffered();
    expect(JSON.parse(await readFile(join(dir, "logins.json"), "utf8")).nonce).not.toBe(nonce);
  });
}

test("without a keychain the key is a private file; a closed keychain loses nothing", async () => {
  const dir = await folder();
  const vault = openLibrary(dir, computer("linux", true).host);
  await vault.add({ cookies: [], passwords: [login] });
  expect((await vault.state()).key).toBe("file");
  const [keyFile = ""] = (await readdir(dir)).filter((name) => name.endsWith(".key"));
  if (process.platform !== "win32")
    expect((await stat(join(dir, keyFile))).mode & 0o777).toBe(0o600);

  const second = await folder();
  const { host, entries } = computer("linux");
  await openLibrary(second, host).add({ cookies: [], passwords: [login] });
  const before = await readFile(join(second, "logins.json"), "utf8");
  entries.clear();
  await expect(openLibrary(second, host).list()).rejects.toThrow("keychain");
  expect(await readFile(join(second, "logins.json"), "utf8")).toBe(before);
});

test("takes over the plain file of the first version", async () => {
  const dir = await folder();
  await writeFile(
    join(dir, "logins.json"),
    JSON.stringify({
      cookies: [cookie("sid", "synthetic-cookie")],
      passwords: [login],
      storage: [],
      offered: true,
    }),
  );
  const vault = openLibrary(dir, computer("linux").host);
  const [item] = await vault.logins.list();
  expect(item?.username).toBe("ada");
  expect((await vault.logins.reveal(item?.id ?? "", "password")).value).toBe(login.password);
  expect(await readFile(join(dir, "logins.json"), "utf8")).not.toContain("synthetic");
  expect(await vault.offered()).toBe(true);
  expect((await vault.storageState()).cookies).toHaveLength(1);
});

test("a broken or altered file is moved aside and the vault starts empty", async () => {
  const dir = await folder();
  const { host } = computer("linux");
  await writeFile(join(dir, "logins.json"), "{half");
  const vault = openLibrary(dir, host);
  expect(await vault.list()).toEqual([]);
  expect((await readdir(dir)).filter((name) => name.startsWith("logins.broken-"))).toHaveLength(1);

  await vault.add({ cookies: [], passwords: [login] });
  const file = JSON.parse(await readFile(join(dir, "logins.json"), "utf8"));
  await writeFile(join(dir, "logins.json"), JSON.stringify({ ...file, lockAfterMinutes: 5 }));
  expect(await openLibrary(dir, host).list()).toEqual([]);
});

test("a password locks the vault until it is given, and after a quiet time", async () => {
  const dir = await folder();
  const { host, entries } = computer("linux");
  const vault = openLibrary(dir, host);
  await vault.add({ cookies: [], passwords: [login] });
  await vault.password({ next: "open sesame", lockAfterMinutes: 10 });
  // The old key left the keychain with the old file.
  expect(entries.size).toBe(0);
  expect(await vault.state()).toEqual({ key: "password", locked: false, lockAfterMinutes: 10 });

  const other = openLibrary(dir, host);
  expect((await other.state()).locked).toBe(true);
  await expect(other.passwordsFor("example.com")).rejects.toBeInstanceOf(VaultLockedError);
  await expect(other.storageState()).rejects.toBeInstanceOf(VaultLockedError);
  await expect(other.absorb(state([cookie("a", "1")]), state([]))).rejects.toBeInstanceOf(
    VaultLockedError,
  );
  expect(await other.offered()).toBe(true);
  await expect(other.unlock("wrong")).rejects.toThrow("Wrong password.");
  await other.unlock("open sesame");
  expect(await other.passwordsFor("example.com")).toEqual([login]);

  setSystemTime(new Date(Date.now() + 11 * 60_000));
  expect((await other.state()).locked).toBe(true);
  await expect(other.use("example.com")).rejects.toBeInstanceOf(VaultLockedError);
  setSystemTime();

  await expect(vault.password({ current: "wrong", next: "", lockAfterMinutes: 0 })).rejects.toThrow(
    "Wrong password.",
  );
  await vault.password({ current: "open sesame", next: "", lockAfterMinutes: 0 });
  expect(await openLibrary(dir, host).passwordsFor("example.com")).toEqual([login]);
  expect(entries.size).toBe(1);
  // Deriving a key from a password is slow on purpose, and this does it five times.
}, 30_000);

test("absorbing keeps what changed, drops sign-outs and leaves newer logins alone", async () => {
  const vault = openLibrary(await folder(), computer("linux").host);
  const seeded = state(
    [cookie("kept", "1"), cookie("renewed", "1"), cookie("out", "1"), cookie("elsewhere", "1")],
    { token: "1", gone: "1" },
  );
  await vault.absorb(seeded, state([]));
  // Another chat's browser meanwhile signed in again on one of them.
  await vault.add({ cookies: [cookie("elsewhere", "2"), cookie("kept", "2")], passwords: [] });
  await vault.absorb(
    state([cookie("kept", "1"), cookie("renewed", "2"), cookie("new", "1")], { token: "2" }),
    seeded,
  );
  const after = await vault.storageState();
  expect(Object.fromEntries(after.cookies.map((entry) => [entry.name, entry.value]))).toEqual({
    kept: "2",
    renewed: "2",
    elsewhere: "2",
    new: "1",
  });
  expect(after.origins).toEqual(state([], { token: "2" }).origins);
});

test("two vaults on one folder keep each other's writes; removing a site forgets it", async () => {
  const dir = await folder();
  const { host } = computer("linux");
  const [first, second] = [openLibrary(dir, host), openLibrary(dir, host)];
  await first.add({ cookies: [cookie("a", "1")], passwords: [login] });
  await Promise.all([
    first.markOffered(),
    second.add({ cookies: [cookie("b", "1", "www.other.org")], passwords: [] }),
  ]);
  expect(await first.list()).toEqual([
    { site: "example.com", cookies: 1, passwords: 1 },
    { site: "other.org", cookies: 1, passwords: 0 },
  ]);
  expect(await second.offered()).toBe(true);
  await first.remove(["example.com"]);
  expect((await second.storageState()).cookies.map((entry) => entry.name)).toEqual(["b"]);
  expect(await second.logins.list()).toEqual([]);
});
