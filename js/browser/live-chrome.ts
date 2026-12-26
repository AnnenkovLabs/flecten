import type { Browser, CDPSession } from "playwright-core";

/** What a Chrome needs to take extensions, at launch and while it runs. */
export const CHROME_EXTENSION_LAUNCH = {
  args: ["--enable-unsafe-extension-debugging"],
  ignoreDefaultArgs: ["--disable-extensions"],
};

/** One unpacked extension, under the id the core gave it. */
export interface Loadable {
  id: string;
  name: string;
  path: string;
}

interface Running {
  browser: Browser;
  /** The id this Chrome gave to every extension. */
  loaded: Map<string, string>;
}

/** Running Chromes and the id each gave to every extension loaded into it. */
export class LiveChrome {
  readonly #sessions = new Map<CDPSession, Running>();

  async attach(browser: Browser, extensions: readonly Loadable[]) {
    const cdp = await browser.newBrowserCDPSession();
    this.#sessions.set(cdp, { browser, loaded: new Map() });
    const problems: string[] = [];
    for (const extension of extensions)
      await this.#load(cdp, extension).catch((error: Error) =>
        problems.push(`${extension.name}: ${error.message}`),
      );
    return { problems, forget: () => void this.#sessions.delete(cdp) };
  }

  async #load(cdp: CDPSession, extension: Loadable): Promise<void> {
    const { id } = await cdp.send("Extensions.loadUnpacked", {
      path: extension.path,
      enableInIncognito: true,
    } as { path: string });
    this.#sessions.get(cdp)?.loaded.set(extension.id, id);
  }

  /** Chrome moves the pages of a removed extension by itself, in the way of the next address. */
  async #remove(cdp: CDPSession, browser: Browser, runtime: string): Promise<void> {
    const pages = browser.contexts().flatMap((context) => context.pages());
    const own = pages.filter((page) => page.url().startsWith(`chrome-extension://${runtime}/`));
    await Promise.all(own.map((page) => page.goto("about:blank").catch(() => undefined)));
    await cdp.send("Extensions.uninstall", { id: runtime });
  }

  /** The new state of one extension everywhere: loaded anew when given, else gone. */
  async set(id: string, extension: Loadable | undefined): Promise<void> {
    for (const [cdp, { browser, loaded }] of this.#sessions) {
      const runtime = loaded.get(id);
      // A browser that has closed needs nothing.
      if (runtime) await this.#remove(cdp, browser, runtime).catch(() => undefined);
      loaded.delete(id);
      if (extension) {
        try {
          await this.#load(cdp, extension);
        } catch (error) {
          if (!String(error).includes("closed")) throw error;
          this.#sessions.delete(cdp);
        }
      }
    }
  }

  runtimeId(id: string): string | undefined {
    for (const { loaded } of this.#sessions.values()) {
      const found = loaded.get(id);
      if (found) return found;
    }
    return undefined;
  }
}
