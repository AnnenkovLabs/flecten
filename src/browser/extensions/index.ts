import { randomUUID } from "node:crypto";
import { mkdir, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import type {
  BrowserExtension,
  ExtensionOffer,
  ExtensionPermission,
} from "../../../shared/browser-library";
import { buildOf, runningBrowsers } from "./live";
import { openPairs } from "./pairs";
import { addedPermissions } from "./permissions";
import { type BuildRecord, type ExtensionRecord, openRecords } from "./records";
import type { Fetch } from "./sources";
import * as packages from "./stage";

/** The extensions of this person's agent browser: one item, up to one build for each browser. */

/** `failed` says which browser did not get its build, and why. */
export type Installed = BrowserExtension & { failed?: packages.FailedBuild[] };

/** Downloaded and unpacked, waiting for a yes. */
export interface Prepared extends ExtensionOffer {
  /** Permissions the installed version did not have; all of them for a new one. */
  added: ExtensionPermission[];
  failed: packages.FailedBuild[];
  /** `enabled: false` installs it switched off, for a later yes. */
  commit(enabled?: boolean): Promise<Installed>;
  discard(): Promise<void>;
}

/** An id must stay one folder name. */
const folderName = (text: string) => {
  if (!text || text.startsWith(".") || text.includes("/") || text.includes("\\"))
    throw new Error(`Not a usable extension id: ${text}`);
  return text;
};

export function openExtensions(dir: string, get: Fetch = fetch) {
  const root = join(dir, "extensions");
  const records = openRecords(root);
  const pairs = openPairs(root, get);
  const running = runningBrowsers();
  const { view, apply } = running;

  async function remove(id: string): Promise<void> {
    const record = await records.find(id);
    await records.change((all) => all.filter((item) => item.id !== id));
    await apply({ ...record, enabled: false });
    // Only our copy: a folder the extension was installed from stays where it is.
    await rm(join(root, id), { recursive: true, force: true });
  }

  const save = (record: ExtensionRecord) =>
    records.change((all) => [...all.filter((item) => item.id !== record.id), record]);

  /** Puts staged builds in place of the installed ones of the same browser. */
  async function place(
    record: ExtensionRecord,
    staged: packages.Staged[],
    failed: packages.FailedBuild[],
  ) {
    // Chrome lets go of the old folder before it is replaced.
    await running.unload(record.id);
    await mkdir(join(root, folderName(record.id)), { recursive: true });
    for (const item of staged) {
      const path = join(root, record.id, item.build.mode);
      await rm(path, { recursive: true, force: true });
      await rename(item.folder, path);
    }
    await save(record);
    try {
      await apply(record);
    } catch (error) {
      const lost = { mode: "devtools" as const, reason: (error as Error).message };
      const builds = record.builds.filter((build) => build.mode !== "devtools");
      if (!builds.length) {
        await remove(record.id);
        throw new Error(packages.failure(lost));
      }
      await rm(join(root, record.id, "devtools"), { recursive: true, force: true });
      const left = { ...record, builds };
      await save(left);
      await apply(left);
      return { ...view(left), failed: [...failed, lost] };
    }
    return { ...view(record), ...(failed.length ? { failed } : {}) };
  }

  /** The item as it would be installed, and the step that installs it. */
  function prepared(
    staged: packages.Staged[],
    face: packages.Staged | ExtensionRecord,
    before: ExtensionRecord | undefined,
    staging: packages.Staging,
    offer: Pick<Prepared, "candidates" | "adaptable" | "failed">,
  ): Prepared {
    const id =
      before?.id ??
      (staged.find((item) => item.build.mode === "devtools") ?? staged[0])?.build.key ??
      "";
    const builds: BuildRecord[] = staged.map((item) => ({
      ...item.build,
      path: join(root, id, item.build.mode),
    }));
    const kept =
      before?.builds.filter((old) => !builds.some((build) => build.mode === old.mode)) ?? [];
    const record: ExtensionRecord = {
      id,
      name: face.name,
      description: face.description,
      ...(face.icon ? { icon: face.icon } : {}),
      enabled: before?.enabled ?? true,
      builds: [...builds, ...kept],
    };
    const addedBy = (build: BuildRecord) =>
      addedPermissions(build.permissions, buildOf(before, build.mode)?.permissions ?? []);
    const discard = () => rm(staging.dir, { recursive: true, force: true });
    return {
      ...offer,
      extension: view(record),
      added: builds.flatMap(addedBy),
      discard,
      async commit(enabled = record.enabled) {
        // Switched off by an update that asks for more: the list shows what is new.
        const marked = record.builds.map((build) => {
          const added = !enabled && before && builds.includes(build) ? addedBy(build) : [];
          return added.length ? { ...build, addedPermissions: added } : build;
        });
        try {
          return await place({ ...record, enabled, builds: marked }, staged, offer.failed);
        } finally {
          await discard();
        }
      },
    };
  }

  async function staging<T>(signal: AbortSignal, work: (at: packages.Staging) => Promise<T>) {
    const at = { dir: join(root, `.staging-${randomUUID().slice(0, 8)}`), signal, get };
    try {
      await mkdir(at.dir, { recursive: true });
      return await work(at);
    } catch (error) {
      await rm(at.dir, { recursive: true, force: true });
      throw error;
    }
  }

  const prepare = (from: string, signal: AbortSignal, choice: packages.Choice = {}) =>
    staging(signal, async (at) => {
      const found = await packages.gather(from, choice, at, pairs);
      const keys = new Set([found.primary, ...found.builds].map((item) => item.build.key));
      const before = (await records.read()).find((record) =>
        record.builds.some((build) => keys.has(build.key)),
      );
      return prepared(found.builds, found.primary, before, at, found);
    });

  /** The newest of every build; one that cannot be fetched stays as it is. */
  const prepareUpdate = (id: string, signal: AbortSignal) =>
    staging(signal, async (at) => {
      const record = await records.find(id);
      const staged: packages.Staged[] = [];
      const failed: packages.FailedBuild[] = [];
      // Adapted builds are made again from the others, so those come first.
      const ordered = [...record.builds].sort(
        (a, b) => Number(a.match === "adapted") - Number(b.match === "adapted"),
      );
      for (const build of ordered) {
        try {
          const fetched = async () => {
            const item = await packages.stageSource(build.from, "original", at);
            if (item.build.key === build.key) return item;
            throw new Error(`${build.from} now holds another extension. Remove it and install it.`);
          };
          let item: packages.Staged;
          if (build.match === "adapted")
            item = await packages.stageAdapted(
              staged.find((other) => other.build.key === build.key) ?? (await fetched()),
              at,
            );
          else item = await fetched();
          item.build.match = build.match;
          staged.push(item);
        } catch (error) {
          signal.throwIfAborted();
          failed.push({ mode: build.mode, reason: (error as Error).message });
        }
      }
      const face = staged[0];
      if (!face) throw new Error(failed.map(packages.failure).join(" "));
      return prepared(staged, face, record, at, { candidates: [], adaptable: false, failed });
    });

  return {
    prepare,
    prepareUpdate,
    remove,
    list: async () => (await records.read()).map(view),
    /** What installing would bring, without installing. */
    async inspect(from: string, signal: AbortSignal): Promise<ExtensionOffer> {
      const { extension, candidates, adaptable, discard } = await prepare(from, signal);
      await discard();
      return { extension, candidates, adaptable };
    },
    async install(from: string, signal: AbortSignal, choice?: packages.Choice): Promise<Installed> {
      return (await prepare(from, signal, choice)).commit();
    },
    /** Adds the missing browser: a store address, or `adapt`. */
    async pair(id: string, other: string, signal: AbortSignal): Promise<Installed> {
      const added = await staging(signal, async (at) => {
        const record = await records.find(id);
        const [build, second] = record.builds;
        if (!build || second) throw new Error(`${record.name} already runs in both browsers.`);
        const item =
          other === "adapt"
            ? await packages.stageAdapted({ folder: build.path, build }, at)
            : await packages.stageOther(other, packages.otherMode(build.mode), at);
        return prepared([item], record, record, at, {
          candidates: [],
          adaptable: false,
          failed: [],
        });
      });
      return added.commit();
    },
    /** A version that asks for more comes switched off; switching it on is the yes. */
    async update(id: string, signal: AbortSignal): Promise<Installed> {
      const next = await prepareUpdate(id, signal);
      return next.commit(next.added.length ? false : undefined);
    },
    async enable(id: string, enabled: boolean): Promise<BrowserExtension> {
      const found = await records.find(id);
      const builds = enabled
        ? found.builds.map(({ addedPermissions: _a, ...build }) => build)
        : found.builds;
      const record = { ...found, enabled, builds };
      await save(record);
      await apply(record);
      return view(record);
    },
    /** The address of the popup or options page in the running Chrome. */
    async pageUrl(id: string, page: "popup" | "options"): Promise<string> {
      const record = await records.find(id);
      const build = buildOf(record, "devtools");
      if (!build)
        throw new Error(`${record.name} has no Chrome build; Firefox pages cannot be opened.`);
      if (!record.enabled) throw new Error(`${record.name} is switched off.`);
      const path = build[page];
      if (!path) throw new Error(`${record.name} has no ${page} page.`);
      const runtime = running.runtimeId(id);
      if (!runtime) throw new Error(`${record.name} is not loaded in the running browser.`);
      return `chrome-extension://${runtime}/${path}`;
    },
    /** Folders for a Camoufox about to start; what it gets counts as current from now on. */
    firefoxPaths: async () => running.firefoxPaths(await records.read()),
    /** Call when the Camoufox process has stopped: nothing waits for a restart then. */
    firefoxClosed: running.firefoxClosed,
    /** Loads into a running Chrome, and keeps it up to date until `forget`. */
    loadInto: async (browser: Parameters<typeof running.loadInto>[0]) =>
      running.loadInto(browser, await records.read()),
    /** Told when the running Camoufox has to start again for a change to take effect. */
    onRestartNeeded: running.onRestartNeeded,
  };
}

export type Extensions = ReturnType<typeof openExtensions>;
export { CHROME_EXTENSION_LAUNCH } from "./live";
