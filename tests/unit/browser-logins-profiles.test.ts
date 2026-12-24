import { afterEach, expect, test } from "bun:test";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Host } from "../../src/browser/logins/host";
import { openLibrary } from "../../src/browser/logins/index";
import { loadKey } from "../../src/browser/logins/key-store";
import { EnvelopeSchema, seal, unseal } from "../../src/browser/logins/seal";
import type { StorageState } from "../../src/browser/types";

const temporary: string[] = [];
afterEach(async () => {
  for (const dir of temporary.splice(0)) await rm(dir, { recursive: true, force: true });
});

/** No keychain at all: the key goes to a private file in the vault's folder. */
const host: Host = {
  home: "/nowhere",
  env: { FLECTEN_SECRET_BACKEND: "file" },
  platform: "linux",
  run: async () => undefined,
};

async function vault() {
  const dir = await mkdtemp(join(tmpdir(), "flp-"));
  temporary.push(dir);
  return { dir, library: openLibrary(dir, host) };
}

const state = (value: string): StorageState => ({
  cookies: [
    {
      name: "session",
      value,
      domain: ".github.com",
      path: "/",
      expires: -1,
      httpOnly: true,
      secure: true,
      sameSite: "Lax",
    },
  ],
  origins: [{ origin: "https://github.com", localStorage: [{ name: "user", value }] }],
});
const nothing: StorageState = { cookies: [], origins: [] };

test("takes over a vault written before profiles", async () => {
  const { dir, library } = await vault();
  await library.absorb(state("old"), nothing);
  await library.add({
    cookies: [],
    passwords: [{ site: "github.com", username: "ann", password: "synthetic-1" }],
  });
  const path = join(dir, "logins.json");
  const envelope = EnvelopeSchema.parse(JSON.parse(await readFile(path, "utf8")));
  const key = await loadKey("file", dir, envelope.keyId, host);
  if (!key) throw new Error("no key");
  const { profiles, projects, ...old } = JSON.parse(unseal(envelope, key) ?? "");
  expect([profiles, projects]).toEqual([[], {}]);
  await writeFile(path, JSON.stringify(seal(envelope, key, JSON.stringify(old))));

  const taken = openLibrary(dir, host);
  expect(await taken.storageState()).toEqual(state("old"));
  expect(await taken.profiles.list()).toEqual([{ id: "main", name: "", sites: 1 }]);
  expect((await taken.use("github.com"))[0]?.password).toBe("synthetic-1");
});

test("two profiles keep their own sign-ins and logins; deleting one frees them", async () => {
  const { library } = await vault();
  const work = await library.profiles.save({ name: " Work " });
  await expect(library.profiles.save({ name: "work" })).rejects.toThrow("that name");
  await expect(library.profiles.save({ name: "Main" })).rejects.toThrow("that name");

  await library.absorb(state("home"), nothing);
  await library.absorb(state("office"), nothing, work.id);
  expect(await library.storageState()).toEqual(state("home"));
  expect(await library.storageState(work.id)).toEqual(state("office"));
  expect((await library.profiles.list())[1]).toEqual({ id: work.id, name: "Work", sites: 1 });

  const password = (username: string) => ({
    site: "github.com",
    username,
    password: "synthetic-2",
  });
  await library.add({ cookies: [], passwords: [password("ann")] });
  await library.add({ cookies: [], passwords: [password("ann-at-work")], profile: work.id });
  // A login that is already saved stays for every profile.
  await library.add({ cookies: [], passwords: [password("ann")], profile: work.id });
  const names = async (profile?: string) =>
    (await library.use("github.com", profile)).map((login) => [
      login.username,
      login.password !== undefined,
    ]);
  expect(await names(work.id)).toEqual([
    ["ann-at-work", true],
    ["ann", true],
  ]);
  expect(await names()).toEqual([
    ["ann", true],
    ["ann-at-work", false],
  ]);

  await library.rememberProfile("/project", work.id);
  expect(await library.profileFor("/project")).toBe(work.id);
  expect(await library.profileFor("/elsewhere")).toBe("main");

  await expect(library.profiles.delete("main")).rejects.toThrow("cannot be deleted");
  await library.profiles.delete(work.id);
  expect(await library.profileFor("/project")).toBe("main");
  expect((await library.logins.list()).map((login) => login.profile)).toEqual([
    undefined,
    undefined,
  ]);
  await expect(library.storageState(work.id)).rejects.toThrow("no longer exists");
  // A browser of the deleted profile closes late: nothing of it comes back.
  await library.absorb(state("late"), nothing, work.id);
  expect(await library.storageState()).toEqual(state("home"));
});
