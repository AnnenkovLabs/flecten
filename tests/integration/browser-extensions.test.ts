import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "playwright-core";
import { launchEngine } from "../../js/browser/launch";
import { LiveChrome } from "../../js/browser/live-chrome";
import { chrome } from "../helpers/browser-host";

const camoufox = process.env.FLECTEN_CAMOUFOX_PATH;

let root: string;
const server = Bun.serve({
  port: 0,
  fetch: () => new Response("<title>t</title><p>x", { headers: { "content-type": "text/html" } }),
});

/** A content script that marks the page with `word`, and a popup. */
async function extension(name: string, version: 2 | 3, word: string): Promise<string> {
  const folder = join(root, name);
  await mkdir(folder, { recursive: true });
  await writeFile(
    join(folder, "manifest.json"),
    JSON.stringify({
      manifest_version: version,
      name,
      version: "1.0",
      // The core adds it to every Chrome build: pages open in the separate context of a chat.
      ...(version === 3 ? { incognito: "split" } : {}),
      [version === 3 ? "action" : "browser_action"]: { default_popup: "popup.html" },
      content_scripts: [{ matches: ["<all_urls>"], js: ["c.js"] }],
      browser_specific_settings: { gecko: { id: `${name}@flecten.test` } },
    }),
  );
  await writeFile(join(folder, "c.js"), `document.documentElement.dataset.lab = "${word}";`);
  await writeFile(join(folder, "popup.html"), "<h1>Popup</h1><button>Run</button>");
  return folder;
}

async function mark(page: Page): Promise<unknown> {
  await page.goto(server.url.href);
  await page.waitForTimeout(300);
  return page.evaluate("document.documentElement.dataset.lab ?? 'none'");
}

beforeAll(async () => {
  root = await mkdtemp(join(tmpdir(), "fbxi-"));
});
afterAll(async () => {
  server.stop(true);
  await rm(root, { recursive: true, force: true });
});

describe.skipIf(!chrome)("extensions in Chrome", () => {
  test("loads live into separate contexts, opens the popup, reloads and switches off", async () => {
    const live = new LiveChrome();
    const path = await extension("live", 3, "one");
    const item = { id: "live", name: "live", path };
    const missing = { id: "gone", name: "Gone", path: join(root, "gone") };
    const parts = { path: chrome as string, addons: [], extensions: [missing] };
    const { browser, problems } = await launchEngine("chrome", parts, live);
    try {
      expect(problems).toHaveLength(1);
      expect(problems[0]).toStartWith("Gone: ");
      await live.set("live", item);
      const page = await (await browser.newContext()).newPage();
      expect(await mark(page)).toBe("one");

      await page.goto(`chrome-extension://${live.runtimeId("live")}/popup.html`);
      expect(await page.ariaSnapshot({ mode: "ai" })).toContain('button "Run"');

      await extension("live", 3, "two");
      await live.set("live", item);
      expect(await mark(page)).toBe("two");

      await live.set("live", undefined);
      expect(await mark(page)).toBe("none");
      expect(live.runtimeId("live")).toBeUndefined();
      await live.set("live", item);
      expect(await mark(page)).toBe("two");
    } finally {
      await browser.close();
    }
    // A browser that has closed takes no part any more.
    await live.set("live", item);
  }, 45_000);
});

describe.skipIf(!camoufox)("add-ons in Camoufox", () => {
  test("a Manifest V2 folder runs after the start", async () => {
    const addons = [await extension("old", 2, "fox")];
    const parts = { path: camoufox as string, addons, extensions: [] };
    const { browser } = await launchEngine("camoufox", parts, new LiveChrome());
    try {
      expect(await mark(await (await browser.newContext()).newPage())).toBe("fox");
    } finally {
      await browser.close();
    }
  }, 45_000);
});
