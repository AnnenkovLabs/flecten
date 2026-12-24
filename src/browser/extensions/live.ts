import type { CDPSession } from "playwright-core";
import type { BrowserMode } from "../../../shared/browser";
import type { BrowserExtension } from "../../../shared/browser-library";
import type { ExtensionRecord } from "./records";

/** What a running Chrome needs to take extensions, at launch and while it runs. */
export const CHROME_EXTENSION_LAUNCH = {
  args: ["--enable-unsafe-extension-debugging"],
  ignoreDefaultArgs: ["--disable-extensions"],
};

export const buildOf = (record: ExtensionRecord | undefined, mode: BrowserMode) =>
  record?.builds.find((build) => build.mode === mode);

/** One Chrome build of an installed extension, under the extension's own id. */
interface Loadable {
  id: string;
  name: string;
  path: string;
}

/** Running Chromes and the id each gave to every extension loaded into it. */
class LiveChrome {
  readonly #sessions = new Map<CDPSession, Map<string, string>>();

  async attach(cdp: CDPSession, records: Loadable[]) {
    this.#sessions.set(cdp, new Map());
    const problems: string[] = [];
    for (const record of records)
      await this.#load(cdp, record).catch((error: Error) =>
        problems.push(`${record.name}: ${error.message}`),
      );
    return { problems, forget: () => void this.#sessions.delete(cdp) };
  }

  async #load(cdp: CDPSession, record: Loadable): Promise<void> {
    const { id } = await cdp.send("Extensions.loadUnpacked", {
      path: record.path,
      enableInIncognito: true,
    } as { path: string });
    this.#sessions.get(cdp)?.set(record.id, id);
  }

  /** The new state of one extension everywhere: loaded anew when given, else gone. */
  async set(id: string, record: Loadable | undefined): Promise<void> {
    for (const [cdp, loaded] of this.#sessions) {
      const runtime = loaded.get(id);
      // A browser that has closed needs nothing.
      if (runtime) await cdp.send("Extensions.uninstall", { id: runtime }).catch(() => undefined);
      loaded.delete(id);
      if (record) {
        try {
          await this.#load(cdp, record);
        } catch (error) {
          if (!String(error).includes("closed")) throw error;
          this.#sessions.delete(cdp);
        }
      }
    }
  }

  runtimeId(id: string): string | undefined {
    for (const loaded of this.#sessions.values()) {
      const found = loaded.get(id);
      if (found) return found;
    }
    return undefined;
  }
}

const loadable = (record: ExtensionRecord): Loadable | undefined => {
  const path = record.enabled ? buildOf(record, "devtools")?.path : undefined;
  return path ? { id: record.id, name: record.name, path } : undefined;
};

/** What the running browsers hold, and what brings them up to date. */
export function runningBrowsers() {
  const chrome = new LiveChrome();
  const restart = new Set<() => void>();
  /** What the running Camoufox was started with; absent while none runs. */
  let firefox: Map<string, string> | undefined;

  return {
    view(record: ExtensionRecord): BrowserExtension {
      const builds = record.builds.map(
        ({ key: _k, path: _p, popup: _u, options: _o, stamp, ...shown }) => ({
          ...shown,
          pending:
            shown.mode === "browse" &&
            firefox !== undefined &&
            firefox.get(record.id) !== (record.enabled ? stamp : undefined),
        }),
      );
      return { ...record, builds };
    },
    /** Chrome changes live; a changed add-on needs Camoufox to start again. */
    async apply(record: ExtensionRecord): Promise<void> {
      await chrome.set(record.id, loadable(record));
      const stamp = record.enabled ? buildOf(record, "browse")?.stamp : undefined;
      if (firefox && firefox.get(record.id) !== stamp) for (const listener of restart) listener();
    },
    /** Lets go of a Chrome folder before it is replaced. */
    unload: (id: string) => chrome.set(id, undefined),
    runtimeId: (id: string) => chrome.runtimeId(id),
    loadInto: (browser: CDPSession, records: ExtensionRecord[]) =>
      chrome.attach(
        browser,
        records.flatMap((record) => loadable(record) ?? []),
      ),
    firefoxPaths(records: ExtensionRecord[]): string[] {
      const enabled = records.flatMap((record) => {
        const build = record.enabled ? buildOf(record, "browse") : undefined;
        return build ? [{ id: record.id, ...build }] : [];
      });
      firefox = new Map(enabled.map((build) => [build.id, build.stamp]));
      return enabled.map((build) => build.path);
    },
    firefoxClosed(): void {
      firefox = undefined;
    },
    onRestartNeeded(listener: () => void): () => void {
      restart.add(listener);
      return () => void restart.delete(listener);
    },
  };
}
