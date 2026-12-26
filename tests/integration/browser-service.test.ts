import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

/** The guard, the vault and what the model reads are tested in `crates/browser/tests`. */

const PAGES: Record<string, string> = {
  "/": `<title>List</title><h1>List</h1>
    <label>Item <input id="item"></label>
    <button onclick="document.querySelector('ul').insertAdjacentHTML('beforeend',
      '<li>' + document.querySelector('#item').value + '</li>')">Add</button><ul></ul>`,
  "/two": "<title>Two</title><h1>Second page</h1><p>The answer is forty two.</p>",
};

describe.skipIf(!chrome)("the browsers of chats in the installed Chrome", () => {
  let server: ReturnType<typeof Bun.serve>;
  let browser: TestBrowserHost;
  let origin: string;
  const sessionId = "test";
  const state = () => browser.states.get(sessionId);

  beforeAll(async () => {
    server = Bun.serve({
      port: 0,
      hostname: "127.0.0.1",
      fetch: (request) =>
        new Response(PAGES[new URL(request.url).pathname] ?? "ok", {
          headers: { "content-type": "text/html" },
        }),
    });
    origin = `http://127.0.0.1:${server.port}`;
    browser = await browserHost();
    await browser.open(sessionId, origin);
  }, 55_000);

  afterAll(async () => {
    await browser.close();
    server.stop(true);
  });

  const ref = (outline: string, line: string) => {
    const at = outline.indexOf(`${line} [`);
    return outline.slice(outline.indexOf("[ref=", at) + 5).split("]")[0] ?? "";
  };

  test("acts, reads, pictures and lists tabs", async () => {
    const looked = await browser.call(sessionId, "look", {});
    expect(looked.text).toContain('heading "List"');
    const acted = await browser.call(sessionId, "act", {
      steps: [
        { do: "fill", ref: ref(looked.text, 'textbox "Item"'), text: "Milk" },
        { do: "click", ref: ref(looked.text, 'button "Add"') },
        { do: "wait", text: "Milk" },
      ],
    });
    expect(acted.notes).toContain("Done: 3 of 3 steps.");
    expect(acted.text).toContain("Milk");
    expect(acted.text).not.toContain('heading "List"');
    await browser.call(sessionId, "go", { url: `${origin}/two` });
    const { texts } = await browser.call(sessionId, "read", {});
    expect(texts?.[0]?.text).toContain("The answer is forty two.");
    const { images } = await browser.call(sessionId, "shot", {});
    // Pictures cross the pipe as text.
    const [{ data }] = images as unknown as [{ data: string }];
    expect(Buffer.from(data, "base64").subarray(0, 2).toString("hex")).toBe("ffd8");
    await browser.call(sessionId, "tabs", { operation: "new", url: origin });
    const { text } = await browser.call(sessionId, "tabs", { operation: "list" });
    expect(text).toContain("tab 2 (active)");
    const visits = browser.told.filter(({ method }) => method === "browser.visited");
    expect(visits.at(0)?.params).toMatchObject({ sessionId, title: "List", by: "agent" });
  }, 55_000);

  test("stops at a step when the person takes control, and waits for them", async () => {
    const looked = await browser.call(sessionId, "look", {});
    await browser.idle(sessionId);
    const reload = { action: "navigate", sessionId, to: "reload" } as const;
    await expect(browser.pane(reload)).rejects.toThrow("Take control");
    const acting = browser.call(sessionId, "act", {
      steps: [
        { do: "fill", ref: ref(looked.text, 'textbox "Item"'), text: "Bread" },
        { do: "wait", text: "never shown" },
        { do: "click", ref: ref(looked.text, 'button "Add"') },
      ],
    });
    while (state()?.step?.do !== "wait") await Bun.sleep(50);
    await browser.pane({ action: "control", sessionId, holder: "person" });
    expect((await acting).taken).toBe(1);
    const holding = browser.ask<{ from: string; timedOut: boolean }>("browser.hold", { sessionId });
    await browser.pane({ action: "navigate", sessionId, to: "url", url: `${origin}/two` });
    while (!state()?.agentWaits) await Bun.sleep(20);
    await browser.pane({ action: "control", sessionId, holder: "agent" });
    const { from, timedOut } = await holding;
    expect(timedOut).toBe(false);
    expect(from).toBe(`${origin}/`);
    const report = await browser.ask<{ page: string }>("browser.report", {
      sessionId,
      from,
      changes: true,
    });
    expect(report.page).toContain(`Address before: ${origin}/\nAddress now: ${origin}/two`);
    expect(report.page).toContain("Second page");
  }, 55_000);

  test("a cancelled wait ends at once and a chat can close while it opens", async () => {
    await browser.idle(sessionId);
    const stop = new AbortController();
    const waiting = browser.call(
      sessionId,
      "act",
      { steps: [{ do: "wait", text: "never shown" }] },
      stop.signal,
    );
    while (state()?.step?.do !== "wait") await Bun.sleep(20);
    const at = Date.now();
    stop.abort(new Error("Stopped by the person"));
    await expect(waiting).rejects.toThrow("Stopped by the person");
    expect(Date.now() - at).toBeLessThan(5_000);

    const opening = browser.open("other", origin);
    await browser.ask("browser.close", { sessionId: "other" });
    await expect(opening).rejects.toThrow("The browser was closed.");
    expect(browser.host.session("other")).toBeUndefined();
  }, 55_000);
});
