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

const PASSWORD = "s3cret&word =1";
/** The vault must never reach the system keychain or the real home from a test. */
const ISOLATED = ["FLECTEN_SECRET_BACKEND", "HOME", "USERPROFILE"] as const;
const LIMITS = {
  maxOutputBytes: 100_000,
  maxOutputLines: 5_000,
  bashTimeoutMs: 60_000,
  readLimitLines: 2_000,
};

const PAGES: Record<string, string> = {
  "/": `<title>List</title><h1>List</h1>
    <label>Item <input id="item"></label>
    <button onclick="document.querySelector('ul').insertAdjacentHTML('beforeend',
      '<li>' + document.querySelector('#item').value + '</li>')">Add</button><ul></ul>`,
  "/two": "<title>Two</title><h1>Second page</h1><p>The answer is forty two.</p>",
  "/login": `<title>Sign in</title><form><label>User <input name="user" autocomplete="username"></label>
    <label>Password <input name="password" type="password"></label><button>Sign in</button></form>
    <p id="out"></p><script>document.querySelector("form").onsubmit = async (event) => {
      event.preventDefault();
      await fetch("/session", { method: "POST", body: new URLSearchParams(new FormData(event.target)) });
      document.querySelector("#out").textContent = "Welcome";
    };</script>`,
};

describe.skipIf(!installedBrowser())("browser tools in the installed Chrome", () => {
  let folder: string;
  let server: ReturnType<typeof Bun.serve>;
  let service: BrowserService;
  let tools: ToolRegistry;
  let context: ToolContext;
  let origin: string;
  const before = ISOLATED.map((name) => [name, process.env[name]] as const);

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
      fetch: (request) =>
        new Response(PAGES[new URL(request.url).pathname] ?? "ok", {
          headers: { "content-type": "text/html" },
        }),
    });
    origin = `http://127.0.0.1:${server.port}`;
    const vault = openVault(folder);
    await vault.add({
      cookies: [],
      passwords: [{ site: "127.0.0.1", username: "ann", password: PASSWORD }],
    });
    // Used without a question here; the approval has its own test.
    for (const item of await vault.logins.list())
      await vault.logins.save({ ...item, use: "always" });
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
  const ref = (outline: string, line: string) => {
    const at = outline.indexOf(`${line} [`);
    return outline.slice(outline.indexOf("[ref=", at) + 5).split("]")[0] ?? "";
  };

  test("opens, loads its tools, acts, reads and lists tabs", async () => {
    expect(tools.unloaded("browser_act")).toBe(true);
    const opened = await run("browser_open", { mode: "devtools", url: origin });
    expect(opened).toContain('heading "List"');
    expect(tools.unloaded("browser_act")).toBe(false);
    expect(tools.unloaded("browser_network")).toBe(false);
    const acted = await run("browser_act", {
      steps: [
        { do: "fill", ref: ref(opened, 'textbox "Item"'), text: "Milk" },
        { do: "click", ref: ref(opened, 'button "Add"') },
        { do: "wait", text: "Milk" },
      ],
    });
    expect(acted).toContain("Done: 3 of 3 steps.");
    expect(acted).toContain("Milk");
    expect(acted).not.toContain('heading "List"');
    await run("browser_go", { url: `${origin}/two` });
    expect(await run("browser_read")).toContain("The answer is forty two.");
    await run("browser_tabs", { operation: "new", url: origin });
    expect(await run("browser_tabs", { operation: "list" })).toContain("tab 2 (active)");
  }, 55_000);

  test("holds a call while the person has control and says what they changed", async () => {
    const outline = await run("browser_look");
    const window = (command: Record<string, unknown>) =>
      browserCommand(service, { sessionId: "test", ...command } as never);
    await expect(window({ action: "navigate", to: "reload" })).rejects.toThrow("Take control");
    const acting = run("browser_act", {
      steps: [
        { do: "fill", ref: ref(outline, 'textbox "Item"'), text: "Bread" },
        { do: "wait", text: "never shown" },
        { do: "click", ref: ref(outline, 'button "Add"') },
      ],
    });
    while (service.session("test")?.step?.do !== "wait") await Bun.sleep(50);
    await window({ action: "control", holder: "person" });
    await window({ action: "navigate", to: "url", url: `${origin}/two` });
    await Bun.sleep(200);
    expect(service.session("test")?.state().agentWaits).toBe(true);
    await window({ action: "control", holder: "agent" });
    const held = await acting;
    expect(held).toContain("The person had control of the browser for");
    expect(held).toContain("Your call stopped after step 1 of 3; steps 2 to 3 were not done.");
    expect(held).toContain(`Address now: ${origin}/two`);
    expect(held).toContain("Second page");
  }, 55_000);

  test("signs in without the password ever reaching a result", async () => {
    await run("browser_go", { url: `${origin}/login` });
    const signed = await run("browser_login");
    expect(signed).toContain("Filled the saved login for 127.0.0.1 as ann");
    await run("browser_act", { steps: [{ do: "wait", text: "Welcome" }] });
    const reply = await browserCommand(service, {
      action: "logs",
      sessionId: "test",
      source: "network",
      after: 0,
    });
    const sent = reply.logs?.find((entry) => JSON.stringify(entry).includes("/session"));
    const request = await run("browser_network", { id: sent && "id" in sent ? sent.id : 0 });
    const field = await run("browser_script", {
      code: "document.querySelector('[type=password]').value",
    });
    expect(request).toContain("password=[[password:127.0.0.1]]");
    expect(field).toContain("[[password:127.0.0.1]]");
    for (const text of [signed, request, field]) {
      expect(text).not.toContain("s3cret");
    }
  }, 55_000);
});
