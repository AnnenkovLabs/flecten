import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { browserCommand } from "../../src/browser/command";
import { installedBrowser } from "../../src/browser/installed";
import { openVault } from "../../src/browser/logins";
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

const PAGE = `<title>Sign in</title><form><label>User <input name="user" autocomplete="username"></label>
  <label>Password <input name="password" type="password"></label><button>Sign in</button></form>
  <button id="key" type="button">Create a passkey</button><p id="out"></p><script>
  document.querySelector("form").onsubmit = (event) => event.preventDefault();
  document.querySelector("#key").onclick = async () => {
    const made = await navigator.credentials.create({ publicKey: {
      rp: { name: "Test" }, challenge: new Uint8Array(32),
      user: { id: new Uint8Array([1]), name: "pat", displayName: "Pat" },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
    } });
    document.querySelector("#out").textContent = "Passkey " + made.type;
  };
</script>`;

describe.skipIf(!installedBrowser())("logins in the installed Chrome", () => {
  const before = ISOLATED.map((name) => [name, process.env[name]] as const);
  let folder: string;
  let server: ReturnType<typeof Bun.serve>;
  let service: BrowserService;
  let tools: ToolRegistry;
  let context: ToolContext;
  let policy: "allow" | "deny" = "deny";
  const pictures: string[] = [];
  const at = (host: string) => `http://${host}:${server.port}/`;

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "flb-"));
    process.env.FLECTEN_SECRET_BACKEND = "file";
    process.env.HOME = folder;
    process.env.USERPROFILE = folder;
    // Chrome on Windows refuses to be driven when the profile has no local data folder.
    await mkdir(join(folder, "AppData", "Local"), { recursive: true });
    server = Bun.serve({
      port: 0,
      hostname: "127.0.0.1",
      fetch: () => new Response(PAGE, { headers: { "content-type": "text/html" } }),
    });
    const vault = openVault(folder);
    const login = { title: "", username: "ann", password: "s3cret-word" };
    await vault.logins.save({ ...login, sites: ["127.0.0.1"], use: "ask" });
    await vault.logins.save({ ...login, sites: ["kept.localhost"], use: "never" });
    service = new BrowserService({ vault, installDir: folder, emit: () => undefined });
    tools = new ToolRegistry(browserTools(service), { limits: LIMITS });
    context = {
      sessionId: "test",
      cwd: folder,
      scratchDir: join(folder, "scratch"),
      logDir: folder,
      signal: new AbortController().signal,
      limits: LIMITS,
      reads: new ReadTracker(),
      saveMedia: async (parts) => {
        pictures.push(...parts.map((part) => part.name ?? ""));
        return [];
      },
      // The rules of the person, as the approval step asks them.
      permissions: {
        decide: () => ({ policy, reason: "The person said no." }),
      } as unknown as NonNullable<ToolContext["permissions"]>,
    };
  });

  afterAll(async () => {
    await service.dispose();
    server.stop(true);
    await rm(folder, { recursive: true, force: true });
    for (const [name, value] of before) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  });

  let calls = 0;
  async function run(name: string, args: Record<string, unknown> = {}): Promise<string> {
    const result = await tools.run({ id: `call-${calls++}`, name, args }, context);
    tools.loadOpened(name, result);
    return [result.error, result.notice, result.output].filter(Boolean).join("\n");
  }
  const person = (command: Record<string, unknown>) =>
    browserCommand(service, { sessionId: "test", ...command } as never);
  const field = () =>
    service.session("test")?.active()?.page.locator("input[type=password]").inputValue();
  const until = async (done: () => unknown) => {
    while (!done()) await Bun.sleep(50);
  };

  test("never fills on another host, nor a login kept to the person", async () => {
    await run("browser_open", { mode: "devtools", url: at("localhost") });
    expect(await run("browser_login")).toContain("No saved login for localhost");
    expect(await field()).toBe("");
    await run("browser_go", { url: at("kept.localhost") });
    expect(await run("browser_login")).toContain("to themselves");
    expect(await field()).toBe("");
    await run("browser_go", { url: at("127.0.0.1") });
    expect(await run("browser_login")).toContain("The person said no.");
    expect(await field()).toBe("");
    policy = "allow";
    const filled = await run("browser_login", { submit: false });
    expect(filled).toContain("Filled the saved login for 127.0.0.1");
    expect(filled).not.toContain("s3cret");
    expect(await field()).toBe("s3cret-word");
    const visited = await run("browser_history", { find: "kept" });
    expect(visited).toContain(at("kept.localhost"));
  }, 55_000);

  test("answers a passkey request of the page", async () => {
    await run("browser_go", { url: at("localhost") });
    const outline = await run("browser_look");
    const ref = outline.split('button "Create a passkey" [ref=')[1]?.split("]")[0];
    const asked = await run("browser_act", { steps: [{ do: "click", ref }] });
    expect(asked).toContain("Use browser_login with passkey.");
    expect(await run("browser_login", { passkey: true })).toContain("Made and saved the passkey");
    expect(await run("browser_look")).toContain("Passkey public-key");
  }, 55_000);

  test("offers to save what the person typed, and takes their drawing", async () => {
    await run("browser_go", { url: at("fresh.localhost") });
    await person({ action: "control", holder: "person" });
    const { page } = service.session("test")?.active() ?? {};
    for (const [selector, text] of [
      ["[name=user]", "kim"],
      ["[name=password]", "typed-by-kim"],
    ]) {
      await page?.locator(selector ?? "").focus();
      await person({ action: "input", input: { kind: "text", text } });
    }
    await person({ action: "input", input: { kind: "key", key: "Enter" } });
    await until(() => service.session("test")?.state().offerSave);
    const offer = service.session("test")?.state().offerSave;
    expect(offer).toMatchObject({ site: "fresh.localhost", username: "kim" });
    await person({ action: "saveLogin", id: offer?.id, choice: "save" });
    expect((await service.vault.passwordsFor("fresh.localhost"))[0]?.password).toBe("typed-by-kim");
    await person({ action: "control", holder: "agent" });

    const box = await page?.locator("form button").boundingBox();
    const drawn = {
      picture: "",
      text: "Make this green",
      marks: [
        {
          kind: "box",
          colour: "green",
          points: [
            { x: (box?.x ?? 0) - 4, y: (box?.y ?? 0) - 4 },
            { x: (box?.x ?? 0) + (box?.width ?? 0) + 4, y: (box?.y ?? 0) + (box?.height ?? 0) + 4 },
          ],
        },
      ],
    };
    const paused = await person({ action: "pause" });
    expect(paused.picture?.length).toBeGreaterThan(1_000);
    // With nothing waiting, the window gets the marked elements to send itself.
    const idle = await person({ action: "resume", drawing: drawn });
    expect(idle.marked).toContain('button "Sign in"');

    await person({ action: "pause" });
    const held = run("browser_look");
    await until(() => service.session("test")?.state().agentWaits);
    await person({ action: "resume", drawing: { ...drawn, picture: paused.picture } });
    const result = await held;
    expect(result).toContain("Make this green");
    expect(result).toContain('button "Sign in"');
    expect(pictures).toHaveLength(1);
  }, 55_000);
});
