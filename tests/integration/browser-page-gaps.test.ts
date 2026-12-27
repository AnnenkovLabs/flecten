import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { rm } from "node:fs/promises";
import { dirname } from "node:path";
import type { Step } from "../../js/browser/steps";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

const FORM = `<title>Form</title><h1>Head</h1><input aria-label="First"><input aria-label="Second">
<button>Plain</button><input type="password" aria-label="Secret" value="hidden-words">
<p style="display:none">Loading</p><p id="busy">Loading</p>
<script>setTimeout(() => document.querySelector("#busy").remove(), 700)</script>
<iframe srcdoc="<button>Inside the frame</button>"></iframe>`;
const FRAMES = `<title>Frames</title>${"<iframe srcdoc=''></iframe>".repeat(11)}
<iframe srcdoc="<p>the last frame</p>"></iframe>`;
const SEND = `<title>Send</title><script>
new WebSocket("ws://" + location.host + "/socket");
fetch("/long", { method: "POST", body: "a".repeat(3000) + "THE-END" });
</script>`;
const FILE = `<title>File</title><a href="/report.csv" download>Get</a>`;

describe.skipIf(!chrome)("what a page does beside the usual", () => {
  const server = Bun.serve({
    port: 0,
    fetch(request, serving) {
      const path = new URL(request.url).pathname;
      if (path === "/socket") return serving.upgrade(request) ? undefined : new Response("no");
      if (path === "/report.csv")
        return new Response("a,b", { headers: { "content-disposition": "attachment" } });
      const pages: Record<string, string> = {
        "/form": FORM,
        "/frames": FRAMES,
        "/send": SEND,
        "/file": FILE,
        "/alert": "<script>alert('early')</script>",
      };
      return new Response(pages[path] ?? "ok", { headers: { "content-type": "text/html" } });
    },
    websocket: { open: (socket) => void socket.send("hello"), message() {} },
  });
  let browser: TestBrowserHost;
  const sessionId = "gaps";
  const session = () => {
    const found = browser.host.session(sessionId);
    if (!found) throw new Error("No browser.");
    return found;
  };
  const page = () => {
    const tab = session().active();
    if (!tab) throw new Error("No tab.");
    return tab.page;
  };
  const url = (path: string) => `http://127.0.0.1:${server.port}${path}`;
  const go = (path: string) => browser.call(sessionId, "go", { url: url(path) });
  const act = (...steps: Step[]) => browser.call(sessionId, "act", { steps });
  const ref = (text: string, name: string) =>
    new RegExp(`"${name}"[^\\n]*\\[ref=(\\w+)\\]`).exec(text)?.[1] ?? "";

  beforeAll(async () => {
    browser = await browserHost();
    await browser.open(sessionId);
  });
  afterAll(async () => {
    const folder = session().folder;
    await browser.close();
    server.stop(true);
    if (dirname(folder).endsWith("flecten-browser"))
      await rm(folder, { recursive: true, force: true });
  });

  test("waits for any visible copy of a text, in frames too", async () => {
    await go("/form");
    const reply = await act(
      { do: "wait", text: "Loading" },
      { do: "wait", gone: "Loading" },
      { do: "wait", text: "Inside the frame" },
    );
    expect(reply.notes).toContain("Done: 3 of 3 steps.");
    expect(await page().locator("#busy").count()).toBe(0);
  }, 30_000);

  test("types into the element it names, and nowhere when that cannot take it", async () => {
    const looked = (await go("/form")).text;
    const reply = await act(
      { do: "click", ref: ref(looked, "First") },
      { do: "type", ref: ref(looked, "Second"), text: "two" },
    );
    expect(reply.ok).toBe(true);
    expect(await page().getByLabel("First").inputValue()).toBe("");
    expect(await page().getByLabel("Second").inputValue()).toBe("two");
    const head = /heading "Head" \[[^\n]*?ref=(\w+)/.exec(looked)?.[1] ?? "";
    const refused = await act({ do: "type", ref: head, text: "x" });
    expect(refused.ok).toBe(false);
  }, 30_000);

  test("reads every frame and reports a dialog that opens during the load", async () => {
    await go("/frames");
    const read = await browser.call(sessionId, "read", {});
    expect(read.texts?.map((frame) => frame.text).join()).toContain("the last frame");

    const started = Date.now();
    const reply = await go("/alert");
    expect(reply.text).toContain("A dialog is open (alert)");
    expect(Date.now() - started).toBeLessThan(10_000);
    await act({ do: "dialog" });
  }, 30_000);

  test("closing a background tab leaves the active one, and a crashed one goes", async () => {
    const first = session().active()?.id ?? 0;
    const second = await session().newTab();
    await session().newTab();
    session().select(first);
    await session().closeTab(second.id);
    expect(session().active()?.id).toBe(first);

    // Only the renderers of this test's own Chrome.
    const chromeOfTest = await page().context().browser()?.newBrowserCDPSession();
    const found = await chromeOfTest?.send("SystemInfo.getProcessInfo");
    for (const { type, id } of found?.processInfo ?? [])
      if (type === "renderer") process.kill(id, "SIGKILL");
    while (session().tabs.has(first)) await Bun.sleep(20);
    expect(session().notices.join()).toContain(`Tab ${first} crashed`);
  }, 30_000);

  test("lists a WebSocket and keeps the whole of a long payload", async () => {
    await go("/send");
    const network = (args: object) =>
      browser.ask<{ text: string }>("browser.devtools", {
        sessionId,
        tool: "network",
        args,
        folder: browser.folder,
      });
    let list = "";
    while (!list.includes("websocket") || !/#\d+ POST 200/.test(list)) {
      await Bun.sleep(50);
      list = (await network({})).text;
    }
    expect(list).toContain("open websocket");
    const id = Number(/#(\d+) POST/.exec(list)?.[1]);
    const detail = (await network({ id })).text;
    const path = /the whole of it is in (\S+)\. The start/.exec(detail)?.[1] ?? "";
    expect(await Bun.file(path).text()).toEndWith("THE-END");
  }, 30_000);

  test("gives the person what they copy and tells them where a download went", async () => {
    await go("/form");
    await browser.pane({ action: "control", sessionId, holder: "person" });
    const input = (kind: "copy" | "cut") =>
      browser.pane({ action: "input", sessionId, input: { kind } });
    await page().getByLabel("First").fill("taken away");
    await page().getByLabel("First").selectText();
    expect((await input("cut")).copied).toBe("taken away");
    expect(await page().getByLabel("First").inputValue()).toBe("");
    await page().getByLabel("Secret").selectText();
    expect((await input("copy")).copied).toBeUndefined();

    await page().goto(url("/file"));
    await page().getByText("Get").click();
    while (!browser.states.get(sessionId)?.saved) await Bun.sleep(20);
    expect(browser.states.get(sessionId)?.saved).toStartWith(browser.folder);
  }, 30_000);
});
