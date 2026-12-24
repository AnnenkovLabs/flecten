import type { Browser, BrowserContext } from "playwright-core";
import { CHROME_EXTENSION_LAUNCH, type Extensions } from "./extensions";
import type { StorageState } from "./types";

/** Starts the two browsers headless and makes their contexts look like this computer. */

export const VIEWPORT = { width: 1280, height: 800 };
const LAUNCH_MS = 60_000;

export interface Engine {
  kind: "chrome" | "camoufox";
  browser: Browser;
  /** Chrome's own user agent without the word Headless. */
  userAgent?: string;
  /** Whether it runs with the person's extensions. */
  extensions: boolean;
  /** Extensions that did not load. */
  problems: string[];
}

/**
 * The environment of this process with Camoufox's own settings. `allowMainWorld` lets the
 * passkey script into the page's world; `addons` are the extensions it starts with.
 */
function camoufoxEnv(addons: string[]): Record<string, string> {
  const env = Object.fromEntries(
    Object.entries(process.env).flatMap(([name, value]) =>
      value === undefined ? [] : [[name, value]],
    ),
  );
  const config = { allowMainWorld: true, ...(addons.length ? { addons } : {}) };
  return { ...env, CAMOU_CONFIG_1: JSON.stringify(config) };
}

/** Without `extensions` the browser starts clean. */
export async function launchEngine(
  kind: Engine["kind"],
  executablePath: string,
  extensions?: Extensions,
): Promise<Engine> {
  // Loaded on first use: it is large and most runs never open a browser.
  const { chromium, firefox } = await import("playwright-core");
  const options = { executablePath, headless: true, timeout: LAUNCH_MS };
  const loaded = { extensions: extensions !== undefined, problems: [] as string[] };
  if (kind === "camoufox") {
    const addons = (await extensions?.firefoxPaths()) ?? [];
    const closed = () => extensions?.firefoxClosed();
    const browser = await firefox
      .launch({ ...options, env: camoufoxEnv(addons) })
      .catch((error: unknown) => {
        closed();
        throw error;
      });
    browser.on("disconnected", closed);
    return { kind, browser, ...loaded };
  }
  const chrome = { ...options, ...(extensions ? CHROME_EXTENSION_LAUNCH : {}) };
  const browser = await chromium
    .launch({ ...chrome, chromiumSandbox: true })
    .catch((error: unknown) => {
      // Some Linux systems forbid the sandbox; every other failure is reported.
      if (!String(error).includes("sandbox")) throw error;
      return chromium.launch({ ...chrome, chromiumSandbox: false });
    });
  if (extensions) {
    const attached = await extensions.loadInto(await browser.newBrowserCDPSession());
    loaded.problems = attached.problems;
    browser.on("disconnected", attached.forget);
  }
  const probe = await browser.newPage();
  const agent = String(await probe.evaluate("navigator.userAgent"));
  await probe.close();
  return { kind, browser, userAgent: agent.replace("HeadlessChrome", "Chrome"), ...loaded };
}

/** A context seeded with the saved logins, and the state it really took over. */
export async function newContext(
  engine: Engine,
  state: StorageState,
): Promise<{ context: BrowserContext; seeded: StorageState }> {
  const system = Intl.DateTimeFormat().resolvedOptions();
  const context = await engine.browser.newContext({
    viewport: VIEWPORT,
    locale: system.locale,
    timezoneId: system.timeZone,
    storageState: state,
    acceptDownloads: true,
    ...(engine.userAgent ? { userAgent: engine.userAgent } : {}),
  });
  // What the browser refused must not count as signed out later.
  return { context, seeded: await context.storageState() };
}
