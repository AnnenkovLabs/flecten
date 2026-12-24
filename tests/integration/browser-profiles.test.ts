import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { installedBrowser } from "../../src/browser/installed";
import { libraryCommand } from "../../src/browser/library";
import { openVault } from "../../src/browser/logins";
import { PasskeyRequests } from "../../src/browser/passkey-requests";
import { BrowserService } from "../../src/browser/service";
import { browserTools } from "../../src/tools/browser";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

/** The vault must never reach the system keychain or the real home from a test. */
const ISOLATED = ["FLECTEN_SECRET_BACKEND", "HOME", "USERPROFILE"] as const;
const LIMITS = {
  maxOutputBytes: 100_000,
  maxOutputLines: 5_000,
  bashTimeoutMs: 60_000,
  readLimitLines: 2_000,
};
const before = ISOLATED.map((name) => [name, process.env[name]] as const);
let folder: string;

beforeAll(async () => {
  folder = await mkdtemp(join(tmpdir(), "flb-"));
  process.env.FLECTEN_SECRET_BACKEND = "file";
  process.env.HOME = folder;
  process.env.USERPROFILE = folder;
  // Chrome on Windows refuses to be driven when the profile has no local data folder.
  await mkdir(join(folder, "AppData", "Local"), { recursive: true });
});

afterAll(async () => {
  await rm(folder, { recursive: true, force: true });
  for (const [name, value] of before) {
    if (value === undefined) delete process.env[name];
    else process.env[name] = value;
  }
});

const login = { title: "", password: "s3cret-word", use: "always" as const };

/** A session cookie after signing in, as a site keeps it. */
async function site(request: Request): Promise<Response> {
  const html = (body: string) =>
    new Response(`<title>Site</title>${body}`, { headers: { "content-type": "text/html" } });
  if (new URL(request.url).pathname === "/code")
    return html('<form><input name="otp" autocomplete="one-time-code"></form>');
  if (request.method === "POST") {
    const user = (await request.formData()).get("user");
    return new Response(null, {
      status: 303,
      headers: { location: "/", "set-cookie": `who=${user}; Path=/; Max-Age=3600` },
    });
  }
  const who = request.headers.get("cookie")?.split("who=")[1];
  if (who) return html(`<h1>Signed in as ${who}</h1>`);
  return html(`<form method="post"><input name="user" autocomplete="username">
    <input name="password" type="password"><button>Sign in</button></form>`);
}

describe.skipIf(!installedBrowser())("profiles in the installed Chrome", () => {
  let server: ReturnType<typeof Bun.serve>;
  let service: BrowserService;
  let tools: ToolRegistry;
  let origin: string;
  let calls = 0;

  beforeAll(async () => {
    server = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: site });
    origin = `http://127.0.0.1:${server.port}/`;
    const vault = openVault(folder);
    for (const username of ["ann", "cat"])
      await vault.logins.save({ ...login, sites: ["127.0.0.1"], username });
    const emit = () => undefined;
    service = new BrowserService({ vault, installDir: folder, project: folder, emit });
    tools = new ToolRegistry(browserTools(service), { limits: LIMITS });
  });

  afterAll(async () => {
    await service.dispose();
    server.stop(true);
  });

  async function run(chat: string, name: string, args: Record<string, unknown> = {}) {
    const context: ToolContext = {
      sessionId: chat,
      cwd: folder,
      scratchDir: join(folder, "scratch"),
      logDir: folder,
      signal: new AbortController().signal,
      limits: LIMITS,
      reads: new ReadTracker(),
    };
    const result = await tools.run({ id: `call-${calls++}`, name, args }, context);
    tools.loadOpened(name, result);
    return [result.error, result.notice, result.output].filter(Boolean).join("\n");
  }
  const open = (chat: string, args: Record<string, unknown> = {}) =>
    run(chat, "browser_open", { mode: "devtools", url: origin, ...args });
  const browserOf = (chat: string) => service.session(chat)?.active()?.page.context().browser();

  test("asks which of two logins, and says nothing of profiles with the main one alone", async () => {
    expect(await open("a")).not.toContain("Profile:");
    const asked = await run("a", "browser_login");
    expect(asked).toContain("2 logins are saved for 127.0.0.1");
    // Two lines for the two, and no word of a profile.
    expect(asked.split("\n").filter((line) => line.startsWith("- "))).toHaveLength(2);
    expect(asked).not.toContain("profile");
    expect(await run("a", "browser_look")).not.toContain("Signed in");
    // Named by the placeholder or the name the list gave, as the agent would.
    const second = asked.split("\n").filter((line) => line.startsWith("- "))[0];
    const username = second?.split(": ").at(-1);
    expect(await run("a", "browser_login", { username })).toContain("Filled the saved login");
  }, 55_000);

  test("keeps two accounts signed in side by side, and after closing both", async () => {
    const work = await service.vault.profiles.save({ name: "Work" });
    await service.vault.logins.save({
      ...login,
      sites: ["127.0.0.1"],
      username: "bob",
      code: "JBSWY3DPEHPK3PXP",
      profile: work.id,
    });
    await service.vault.logins.save({ ...login, sites: ["other.localhost"], username: "eve" });
    const first = await run("a", "browser_look");
    const who = first.split("Signed in as ")[1]?.split('"')[0] ?? "";
    expect(who).not.toBe("");

    const opened = await open("b", { profile: "work" });
    expect(opened).toContain("Profile: Work. Others: main.");
    // The only login of this profile is used without asking which.
    expect(await run("b", "browser_login")).toContain("Filled the saved login");
    const shown = (chat: string) =>
      service.session(chat)?.active()?.page.locator("h1").textContent();
    // One browser process, a context of its own for each chat.
    expect(browserOf("b")).toBe(browserOf("a") as never);
    expect(await shown("b")).toBe("Signed in as bob");
    expect(await shown("a")).toBe(`Signed in as ${who}`);

    await run("a", "browser_close");
    await run("b", "browser_close");
    await open("a", { profile: "main" });
    await open("b", { profile: "Work" });
    expect(["Signed in as ann", "Signed in as cat"]).toContain((await shown("a")) ?? "");
    expect(await shown("b")).toBe("Signed in as bob");
    // A chat that names none gets the one the project named last.
    await open("c");
    expect(service.session("c")?.state().profile).toBe("Work");
  }, 55_000);

  test("does not use another profile's one-time code", async () => {
    await run("a", "browser_go", { url: `${origin}code` });
    expect(await run("a", "browser_login")).toContain("belongs to the profile Work");
    const field = service.session("a")?.active()?.page.locator("input");
    expect(await field?.inputValue()).toBe("");
    const moved = await open("a", { profile: "Work" });
    expect(moved).toContain("opened again with the sign-ins of the profile Work");
  }, 55_000);

  test("moves to the wanted profile on unlock, unless the browser was used", async () => {
    for (const chat of ["a", "b", "c"]) await run(chat, "browser_close");
    const password = "vault-pass-1";
    await service.vault.password({ next: password, lockAfterMinutes: 60 });
    service.vault.lock();
    expect(await open("idle", { profile: "Work" })).toContain("locked");
    await open("used", { profile: "Work" });
    await run("used", "browser_go", { url: `${origin}code` });
    expect(service.session("idle")?.state().profile).toBe("");

    await libraryCommand(service, { action: "vault.unlock", password });
    expect(service.session("idle")?.state().profile).toBe("Work");
    const heading = service.session("idle")?.active()?.page.locator("h1");
    expect(await heading?.textContent()).toBe("Signed in as bob");
    expect(service.session("used")?.state().profile).toBe("");
    expect(await run("used", "browser_look")).toContain('browser_open with profile "Work"');
  }, 55_000);
});

describe("passkeys and profiles", () => {
  const origin = "https://shop.example";
  const bytes = (text: string) => Buffer.from(text).toString("base64url");
  const request = (options: unknown) => ({
    origin,
    options,
    conditional: false,
    signal: new AbortController().signal,
  });

  test("a new passkey stays in the profile it was made in", async () => {
    const vault = openVault(join(folder, "made"));
    const work = await vault.profiles.save({ name: "Work" });
    const make = (user: string, profile?: string) =>
      vault.createPasskey(
        {
          rp: { name: "Shop" },
          user: { id: bytes(user), name: "ann", displayName: "ann" },
          challenge: bytes("challenge"),
          pubKeyCredParams: [{ type: "public-key", alg: -7 }],
        },
        origin,
        profile,
      );
    await make("work", work.id);
    await make("home");
    const made = await vault.logins.list();
    expect(made.map((item) => [item.profile, item.passkeys])).toContainEqual([work.id, 1]);
    expect(made.map((item) => [item.profile, item.passkeys])).toContainEqual([undefined, 1]);
  });

  test("never offers nor signs with a passkey of another profile", async () => {
    const vault = openVault(join(folder, "keys"));
    const work = await vault.profiles.save({ name: "Work" });
    for (const name of ["ann", "bob"])
      await vault.createPasskey(
        {
          rp: { name: "Shop" },
          user: { id: bytes(name), name, displayName: name },
          challenge: bytes("challenge"),
          pubKeyCredParams: [{ type: "public-key", alg: -7 }],
        },
        origin,
      );
    const bob = (await vault.logins.list()).find((item) => item.username === "bob");
    const kept = { id: bob?.id, title: "Shop", sites: ["shop.example"], username: "bob" };
    await vault.logins.save({ ...kept, use: "always", profile: work.id });

    const passkeys = new PasskeyRequests(vault, () => undefined, "main");
    const get = () =>
      passkeys.handlers.get(request({ challenge: bytes("c") }) as never).then(
        () => "signed",
        (error: Error) => error.name,
      );
    const first = get();
    while (!passkeys.shown) await Bun.sleep(5);
    expect(passkeys.shown.logins.map((entry) => entry.username)).toEqual(["ann"]);
    // A window that names another login is refused.
    await passkeys.person(passkeys.shown.id, bob?.id);
    expect(await first).toBe("NotAllowedError");

    await vault.logins.delete(
      (await vault.logins.list()).filter((item) => item.username === "ann").map(({ id }) => id),
    );
    void get();
    while (!passkeys.notice()) await Bun.sleep(5);
    expect(passkeys.shown).toBeUndefined();
    const answer = await passkeys.answer(
      async () => undefined,
      async () => undefined,
    );
    expect(answer).toMatchObject({ ok: false });
    expect(answer.note).toContain("belongs to the profile Work");
  });
});
