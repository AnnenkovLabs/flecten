import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Browser, type CDPSession, chromium } from "playwright-core";
import { watchLogs } from "../../src/browser/devtools/logs";
import { installedBrowser } from "../../src/browser/installed";
import { devtoolsTools } from "../../src/tools/browser/devtools";
import type { DevtoolsTab } from "../../src/tools/browser/devtools-tool";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const chrome = installedBrowser();

const PAGE = `<!doctype html><html><head><title>Fixture</title>
<link rel="stylesheet" href="/app.css"><script src="/slow.js"></script></head><body>
<h1>Fixture</h1>
<p class="note">Faint note</p>
<img src="/hero.bmp" alt="hero" width="600" height="400">
<button id="leak" onclick="leak()">Leak</button>
<script>
  function leak() {
    const box = document.createElement("div");
    box.append(document.createElement("span"));
    document.body.append(box);
    box.remove();
    window.leaked = [box];
  }
  fetch("/missing");
  fetch("OTHER/data").catch(() => {});
</script>
<script src="/app.min.js"></script></body></html>`;

// "AAEA": every generated column of line 1 comes from line 3 of the first source.
const MAP = JSON.stringify({ version: 3, sources: ["src/app.ts"], mappings: "AAEA" });
const CSS = `body { background: white }
.note { color: rgb(150, 150, 150) }
p.note { color: rgb(170, 170, 170) }
@media (prefers-color-scheme: dark) { body { background: rgb(0, 0, 0) } }`;

/** A 24-bit picture of noise: Chrome ignores flat ones when it picks the largest paint. */
function noise(width: number, height: number): Uint8Array<ArrayBuffer> {
  const file = new Uint8Array(54 + width * height * 3);
  crypto.getRandomValues(file.subarray(54, 54 + 65_536));
  for (let at = 54 + 65_536; at < file.length; at += 65_536)
    file.copyWithin(at, 54, 54 + Math.min(65_536, file.length - at));
  const view = new DataView(file.buffer);
  view.setUint16(0, 0x424d);
  view.setUint32(2, file.length, true);
  view.setUint32(10, 54, true);
  view.setUint32(14, 40, true);
  view.setInt32(18, width, true);
  view.setInt32(22, height, true);
  view.setUint16(26, 1, true);
  view.setUint16(28, 24, true);
  return file;
}

describe.skipIf(!chrome)("DevTools tools in Chrome", () => {
  const other = Bun.serve({ port: 0, fetch: () => new Response("no cors here") });
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      const send = (body: string, type: string) =>
        new Response(body, { headers: { "content-type": type } });
      if (path === "/")
        return send(PAGE.replace("OTHER", `http://127.0.0.1:${other.port}`), "text/html");
      if (path === "/app.css") return send(CSS, "text/css");
      if (path === "/slow.js") {
        await Bun.sleep(300);
        return send("window.slow = true", "text/javascript");
      }
      if (path === "/app.min.js")
        return send(
          'setTimeout(function boom(){throw new Error("kaboom")},0)\n//# sourceMappingURL=app.min.js.map',
          "text/javascript",
        );
      if (path === "/app.min.js.map") return send(MAP, "application/json");
      if (path === "/hero.bmp")
        return new Response(noise(600, 400), { headers: { "content-type": "image/bmp" } });
      if (path === "/api/data") return send('{"ok":true}', "application/json");
      return new Response("nothing here", { status: 404 });
    },
  });
  let browser: Browser;
  let tab: DevtoolsTab;
  let folder: string;
  let context: ToolContext;

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "fbd-"));
    browser = await chromium.launch({ executablePath: chrome as string });
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    let session: Promise<CDPSession> | undefined;
    tab = {
      id: 1,
      page,
      mode: "devtools",
      locator: (ref) => page.locator(`aria-ref=${ref}`),
      cdp: () => {
        session ??= page.context().newCDPSession(page);
        return session;
      },
      ...watchLogs(page),
    };
    context = {
      sessionId: "test",
      cwd: folder,
      scratchDir: join(folder, "scratch"),
      signal: new AbortController().signal,
      reads: new ReadTracker(),
    } as ToolContext;
    await page.goto(`http://localhost:${server.port}/`, { waitUntil: "networkidle" });
    await Bun.sleep(300);
  }, 30_000);

  afterAll(async () => {
    tab?.dispose();
    await browser?.close();
    server.stop(true);
    other.stop(true);
    await rm(folder, { recursive: true, force: true });
  });

  async function run(name: string, args: Record<string, unknown> = {}): Promise<string> {
    const tool = devtoolsTools({ tab: async () => tab }).find((item) => item.name === name);
    if (!tool) throw new Error(`no tool ${name}`);
    const result = await tool.execute(tool.schema.parse(args), context);
    if (!result.ok) throw new Error(result.error);
    return result.output;
  }

  const idOf = (text: string, part: string) => {
    const line = text.split("\n").find((item) => item.includes(part)) ?? "";
    return Number(line.slice(line.indexOf("#") + 1).split(" ")[0]);
  };

  test("console and network name the faults and their causes", async () => {
    const messages = await run("browser_console", { level: "error" });
    expect(messages).toContain("kaboom");
    expect(messages).toContain("src/app.ts:3:1");
    const detail = await run("browser_console", { id: idOf(messages, "kaboom") });
    expect(detail).toContain("src/app.ts:3:1");

    const requests = await run("browser_network");
    expect(requests).toContain("GET 404");
    expect(requests).toContain("CORS: MissingAllowOriginHeader");
    const missing = await run("browser_network", { id: idOf(requests, "/missing") });
    expect(missing).toContain("nothing here");
    expect(missing).toContain("Started by");
    await run("browser_network", { id: idOf(requests, "/app.css"), saveTo: "saved.css" });
    expect(await Bun.file(join(folder, "saved.css")).text()).toBe(CSS);
  }, 30_000);

  test("script, mock and emulation change what the page gets", async () => {
    expect(await run("browser_script", { code: "document.title" })).toContain('"Fixture"');
    await run("browser_mock", { operation: "add", match: "**/api/data", status: 503, body: "{}" });
    const status = await run("browser_script", {
      code: 'const reply = await fetch("/api/data"); return reply.status;',
    });
    expect(status).toContain("503");
    expect(await run("browser_mock", { operation: "list" })).toContain("hit 1 time");
    await run("browser_mock", { operation: "remove" });

    const background = { code: "getComputedStyle(document.body).backgroundColor" };
    expect(await run("browser_emulate", { colorScheme: "dark", device: "iphone-se" })).toContain(
      "375x667",
    );
    expect(await run("browser_script", background)).toContain("rgb(0, 0, 0)");
    await run("browser_emulate", { reset: true });
    expect(await run("browser_script", { code: "innerWidth" })).toContain("1280");
    expect(await run("browser_script", background)).toContain("rgb(255, 255, 255)");
  }, 30_000);

  test("styles name the winning rule and what it overrides", async () => {
    const outline = await tab.page.ariaSnapshot({ mode: "ai" });
    const line = outline.split("\n").find((item) => item.includes("Faint note")) ?? "";
    const ref = line.slice(line.indexOf("[ref=") + 5).split("]")[0] ?? "";
    const styles = await run("browser_styles", { ref });
    expect(styles).toContain("color: rgb(170, 170, 170)  <- p.note (app.css:3)");
    expect(styles).toContain("overrides .note (app.css:2)");
    const given = await run("browser_script", { code: "args[0].textContent", refs: [ref] });
    expect(given).toContain("Faint note");
  }, 30_000);

  test("a recorded load finds the largest paint and the blocking script", async () => {
    const report = await run("browser_performance", { operation: "load" });
    expect(report).toContain("LCP");
    expect(report).toContain("slow.js");
    expect(report.length).toBeLessThan(2_500);
    expect(await run("browser_performance", { operation: "insight", name: "lcp" })).toContain(
      "hero",
    );
  }, 60_000);

  test("two snapshots show the leaked node and what holds it", async () => {
    await run("browser_memory", { operation: "snapshot" });
    await tab.page.click("#leak");
    await run("browser_memory", { operation: "snapshot" });
    const compared = await run("browser_memory", { operation: "compare" });
    expect(compared).toContain("NEW detached");
    expect(compared).toContain("<div>: 1 new, 1 detached");
    const held = await run("browser_memory", { operation: "retainers", class: "<div>" });
    expect(held).toContain("Window [JSGlobalObject] .leaked");
    expect(await run("browser_memory", { operation: "summary" })).toContain("retained size");
  }, 90_000);

  test("the audit reports contrast with the colours", async () => {
    const report = await run("browser_audit");
    expect(report).toContain("text below AA contrast");
    expect(report).toContain("#aaaaaa on #ffffff");
    expect(report).toContain("no main landmark");
    expect(report).toContain("console errors: ");
  }, 30_000);
});
