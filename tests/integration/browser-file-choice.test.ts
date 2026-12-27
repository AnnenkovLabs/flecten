import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { rm } from "node:fs/promises";
import { dirname } from "node:path";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

const FIELD = `<title>Field</title><input type="file" multiple accept=".txt,.bin">
<p id="out"></p><script>
document.querySelector("input").addEventListener("change", async (event) => {
  const files = [...event.target.files];
  const read = await Promise.all(files.map(async (file) => file.name + "=" + (await file.text())));
  document.querySelector("#out").textContent = read.join(";");
});
</script>`;

describe.skipIf(!chrome)("a file field under the person's control", () => {
  const server = Bun.serve({
    port: 0,
    fetch: () => new Response(FIELD, { headers: { "content-type": "text/html" } }),
  });
  let browser: TestBrowserHost;
  const sessionId = "files";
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
  const chooser = () => browser.states.get(sessionId)?.chooser;
  const control = (holder: "agent" | "person") =>
    browser.pane({ action: "control", sessionId, holder });
  async function click() {
    const box = await page().locator("input").boundingBox();
    if (!box) throw new Error("No field.");
    const at = { x: box.x + 5, y: box.y + 5, button: "left" as const, clicks: 1 };
    for (const kind of ["down", "up"] as const)
      await browser.pane({ action: "input", sessionId, input: { kind, ...at } });
  }
  async function waiting() {
    while (!chooser()) await Bun.sleep(10);
    return chooser()?.id ?? "";
  }
  const send = (id: string, file: number, name: string, text: string) =>
    browser.pane({
      action: "files",
      sessionId,
      id,
      piece: { file, name, mimeType: "text/plain", data: btoa(text) },
    });

  beforeAll(async () => {
    browser = await browserHost();
    await browser.open(sessionId, `http://127.0.0.1:${server.port}/`);
  });
  afterAll(async () => {
    const folder = session().folder;
    await browser.close();
    server.stop(true);
    if (dirname(folder).endsWith("flecten-browser"))
      await rm(folder, { recursive: true, force: true });
  });

  test("puts the chosen files into the page, and ends with the page or the control", async () => {
    await control("person");
    await click();
    const id = await waiting();
    expect(chooser()).toMatchObject({ multiple: true, accept: ".txt,.bin" });
    await send(id, 0, "a.txt", "first ");
    await send(id, 0, "a.txt", "second");
    await send(id, 1, "b.txt", "other");
    await browser.pane({ action: "files", sessionId, id, end: "send" });
    expect(chooser()).toBeUndefined();
    const out = page().locator("#out");
    while (!(await out.textContent())) await Bun.sleep(10);
    expect(await out.textContent()).toBe("a.txt=first second;b.txt=other");

    await click();
    await waiting();
    await page().reload();
    while (chooser()) await Bun.sleep(10);

    await click();
    await waiting();
    await control("agent");
    expect(chooser()).toBeUndefined();
    // The agent's own upload step takes the chooser; the person is not asked.
    await page().locator("input").click();
    await Bun.sleep(300);
    expect(chooser()).toBeUndefined();
  }, 30_000);
});
