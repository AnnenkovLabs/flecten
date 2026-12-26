import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import type { BrowserMark } from "../../shared/browser";
import { authenticator } from "../helpers/authenticator";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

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

const login = (id: string, site: string, use: "ask" | "never") => ({
  id,
  title: site,
  site,
  username: "ann",
  use,
  hasPassword: use !== "never",
  hasCode: false,
  passkeys: [],
});

describe.skipIf(!chrome)("logins in the installed Chrome", () => {
  let server: ReturnType<typeof Bun.serve>;
  let browser: TestBrowserHost;
  let allowed = false;
  const saved: Record<string, unknown>[] = [];
  const passkey = authenticator("localhost", "u1");
  const sessionId = "test";
  const state = () => browser.states.get(sessionId);
  const at = (host: string) => `http://${host}:${server.port}/`;
  const go = (host: string) => browser.call(sessionId, "go", { url: at(host) });

  beforeAll(async () => {
    server = Bun.serve({
      port: 0,
      hostname: "127.0.0.1",
      fetch: () => new Response(PAGE, { headers: { "content-type": "text/html" } }),
    });
    const all = [login("a", "127.0.0.1", "ask"), login("k", "kept.localhost", "never")];
    const fitting = (site: unknown) => all.filter((item) => item.site === site);
    browser = await browserHost({
      logins: ({ site }) => ({ logins: fitting(site), profiles: { main: "main" } }),
      "logins.known": () => [],
      "logins.approve": () => {
        if (!allowed) throw new Error("The person said no.");
      },
      "logins.secret": ({ kind }) => (kind === "password" ? "s3cret-word" : null),
      "logins.offer": ({ site }) => ({ site, update: false }),
      "logins.save": (params) => void saved.push(params),
      "passkeys.create": ({ options, origin }) => passkey.create(options, origin as string),
    });
    await browser.open(sessionId, at("localhost"));
  }, 55_000);

  afterAll(async () => {
    await browser.close();
    server.stop(true);
  });

  const page = () => browser.host.session(sessionId)?.active()?.page;
  const field = () => page()?.locator("input[type=password]").inputValue();
  const until = async (done: () => unknown) => {
    while (!done()) await Bun.sleep(50);
  };

  test("never fills on another host, nor a login kept to the person", async () => {
    const none = await browser.call(sessionId, "login", {});
    expect(none.notes.join()).toContain("No saved login for localhost");
    await go("kept.localhost");
    const kept = await browser.call(sessionId, "login", {});
    expect(kept.notes.join()).toContain("to themselves");
    expect(await field()).toBe("");
    await go("127.0.0.1");
    await expect(browser.call(sessionId, "login", {})).rejects.toThrow("The person said no.");
    expect(await field()).toBe("");
    allowed = true;
    const filled = await browser.call(sessionId, "login", { submit: false });
    expect(filled.notes.join()).toContain("Filled the saved login for 127.0.0.1");
    expect(JSON.stringify(filled)).not.toContain("s3cret");
    expect(await field()).toBe("s3cret-word");
  }, 55_000);

  test("answers a passkey request of the page", async () => {
    await go("localhost");
    const { text } = await browser.call(sessionId, "look", {});
    const ref = text.split('button "Create a passkey" [ref=')[1]?.split("]")[0];
    const asked = await browser.call(sessionId, "act", { steps: [{ do: "click", ref }] });
    expect(asked.notes.join()).toContain("Use browser_login with passkey.");
    const answered = await browser.call(sessionId, "login", { passkey: true });
    expect(answered.notes.join()).toContain("Made and saved the passkey");
    expect((await browser.call(sessionId, "look", {})).text).toContain("Passkey public-key");
  }, 55_000);

  test("offers to save what the person typed, and takes their drawing", async () => {
    await go("fresh.localhost");
    await browser.pane({ action: "control", sessionId, holder: "person" });
    for (const [selector, text] of [
      ["[name=user]", "kim"],
      ["[name=password]", "typed-by-kim"],
    ] as const) {
      await page()?.locator(selector).focus();
      await browser.pane({ action: "input", sessionId, input: { kind: "text", text } });
    }
    await browser.pane({ action: "input", sessionId, input: { kind: "key", key: "Enter" } });
    await until(() => state()?.offerSave);
    const offer = state()?.offerSave;
    expect(offer).toMatchObject({ site: "fresh.localhost", username: "kim" });
    const sent = { site: "fresh.localhost", username: "kim", password: "typed-by-kim" };
    expect(browser.told).toContainEqual({ method: "logins.sent", params: { sessionId, ...sent } });
    await browser.pane({ action: "saveLogin", sessionId, id: offer?.id ?? "", choice: "save" });
    expect(saved).toEqual([{ ...sent, profile: "main" }]);
    await browser.pane({ action: "control", sessionId, holder: "agent" });
    expect((await browser.call(sessionId, "look", {})).text).not.toContain("typed-by-kim");

    const box = await page()?.locator("form button").boundingBox();
    const { x = 0, y = 0, width = 0, height = 0 } = box ?? {};
    const corners = [
      { x: x - 4, y: y - 4 },
      { x: x + width + 4, y: y + height + 4 },
    ];
    const marks: BrowserMark[] = [{ kind: "box", colour: "green", points: corners }];
    const drawing = { picture: "", text: "Make this green", marks };
    const paused = await browser.pane({ action: "pause", sessionId });
    expect(paused.picture?.length).toBeGreaterThan(1_000);
    // With nothing waiting, the window gets the marked elements to send itself.
    const idle = await browser.pane({ action: "resume", sessionId, drawing });
    expect(idle.marked).toContain('button "Sign in"');

    await browser.pane({ action: "pause", sessionId });
    const held = browser.ask("browser.hold", { sessionId });
    await until(() => state()?.agentWaits);
    await browser.pane({ action: "resume", sessionId, drawing });
    await held;
    const drawn = await browser.ask<{ marked: string }>("browser.drawing", { sessionId });
    expect(drawn.marked).toContain('button "Sign in"');
    expect(await browser.ask("browser.drawing", { sessionId })).toBeNull();
  }, 55_000);
});
