import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, firefox, type Page } from "playwright-core";
import { CHROME_EXTENSION_LAUNCH, openExtensions } from "../../src/browser/extensions";
import { installedBrowser } from "../../src/browser/installed";

const chrome = installedBrowser();
const camoufox = process.env.FLECTEN_CAMOUFOX_PATH;
const signal = new AbortController().signal;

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
    const extensions = openExtensions(join(root, "a"));
    const folder = await extension("live", 3, "one");
    const browser = await chromium.launch({
      ...CHROME_EXTENSION_LAUNCH,
      executablePath: chrome as string,
    });
    try {
      expect((await extensions.loadInto(await browser.newBrowserCDPSession())).problems).toEqual(
        [],
      );
      const { id } = await extensions.install(folder, signal);
      const page = await (await browser.newContext()).newPage();
      expect(await mark(page)).toBe("one");

      await page.goto(await extensions.pageUrl(id, "popup"));
      expect(await page.ariaSnapshot({ mode: "ai" })).toContain('button "Run"');

      await extension("live", 3, "two");
      await extensions.update(id, signal);
      expect(await mark(page)).toBe("two");

      await extensions.enable(id, false);
      expect(await mark(page)).toBe("none");
      await extensions.enable(id, true);
      expect(await mark(page)).toBe("two");
    } finally {
      await browser.close();
    }
  }, 45_000);
});

describe.skipIf(!camoufox)("add-ons in Camoufox", () => {
  test("an adapted Chrome package runs its content script and its worker", async () => {
    const folder = join(root, "chrome-only");
    await mkdir(folder, { recursive: true });
    await writeFile(
      join(folder, "manifest.json"),
      JSON.stringify({
        manifest_version: 3,
        name: "chrome-only",
        version: "1.0",
        background: { service_worker: "bg.js" },
        content_scripts: [{ matches: ["<all_urls>"], js: ["c.js"] }],
      }),
    );
    await writeFile(
      join(folder, "bg.js"),
      'chrome.runtime.onMessage.addListener((_m, _s, reply) => reply("worker"));',
    );
    await writeFile(
      join(folder, "c.js"),
      'chrome.runtime.sendMessage("", (answer) => (document.documentElement.dataset.lab = answer));',
    );
    const extensions = openExtensions(join(root, "c"));
    await extensions.install(folder, signal, { modes: ["browse"], other: "adapt" });
    const browser = await firefox.launch({
      executablePath: camoufox as string,
      env: {
        ...(process.env as Record<string, string>),
        CAMOU_CONFIG_1: JSON.stringify({ addons: await extensions.firefoxPaths() }),
      },
    });
    try {
      expect(await mark(await (await browser.newContext()).newPage())).toBe("worker");
    } finally {
      await browser.close();
    }
  }, 45_000);

  test("a Manifest V2 folder runs after the start", async () => {
    const extensions = openExtensions(join(root, "b"));
    const old = await extensions.install(await extension("old", 2, "fox"), signal);
    expect(old.builds.map((build) => build.mode)).toEqual(["browse"]);
    const browser = await firefox.launch({
      executablePath: camoufox as string,
      env: {
        ...(process.env as Record<string, string>),
        CAMOU_CONFIG_1: JSON.stringify({ addons: await extensions.firefoxPaths() }),
      },
    });
    try {
      expect(await mark(await (await browser.newContext()).newPage())).toBe("fox");
    } finally {
      await browser.close();
    }
  }, 45_000);
});
