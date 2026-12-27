import {
  type MarketplaceAction,
  type MarketplaceEntry,
  type MarketplaceState,
  MarketplaceStateSchema,
} from "../../../../shared/module-marketplace";
import {
  type ModuleChange,
  type ModuleState,
  ModuleStateSchema,
  type ModuleView,
} from "../../../../shared/modules";
import { getDesktop, pickModule, requestAgent, revealPath } from "../desktop";
import { t } from "../i18n.svelte";
import { settings } from "../settings.svelte";

export class ModulesSettingsStore {
  snapshot = $state<ModuleState>({
    revision: 0,
    modules: [],
    active: [],
    surfaces: [],
    interfaces: [],
    errors: [],
  });
  catalog = $state<MarketplaceState>({ sources: [], entries: [], errors: [] });
  tab = $state<"marketplace" | "installed">("marketplace");
  catalogUrl = $state("");
  query = $state("");
  category = $state("all");
  selected = $state<MarketplaceEntry | null>(null);
  busy = $state(false);
  /** A download from a catalog runs; installed modules can be changed meanwhile. */
  installing = $state(false);
  loading = $state(true);
  error = $state("");
  notice = $state("");

  constructor(readonly onSync?: () => void) {}

  get locked(): boolean {
    return this.busy || settings.dirty;
  }
  get filtered(): MarketplaceEntry[] {
    const query = this.query.trim().toLocaleLowerCase();
    return this.catalog.entries.filter(
      (entry) =>
        (this.category === "all" || entry.category === this.category) &&
        [entry.title, entry.name, entry.description, entry.publisher, ...entry.capabilities]
          .join(" ")
          .toLocaleLowerCase()
          .includes(query),
    );
  }
  installed(entry: MarketplaceEntry): ModuleView | undefined {
    return this.snapshot.modules.find((module) => module.name === entry.name);
  }

  /** Whether the project has the version that the catalog offers. */
  isCurrent(entry: MarketplaceEntry): boolean {
    return this.installed(entry)?.version === entry.version;
  }

  async load(): Promise<void> {
    this.loading = true;
    await this.marketplace({ action: "list" });
    this.loading = false;
  }
  async refreshInstalled(): Promise<void> {
    if (this.busy) return;
    try {
      const response = await requestAgent({ type: "modules.list" });
      if (!response.ok) throw new Error(response.error ?? t("Could not load modules"));
      this.snapshot = ModuleStateSchema.parse(response.moduleState);
    } catch (cause) {
      this.error = cause instanceof Error ? cause.message : String(cause);
    }
  }
  async marketplace(input: MarketplaceAction): Promise<void> {
    const install = input.action === "install";
    if (this.busy || (install && this.installing)) return;
    if (install) this.installing = true;
    else this.busy = true;
    this.error = "";
    this.notice = "";
    try {
      const response = await requestAgent({ type: "modules.marketplace", ...input }, 180_000);
      if (!response.ok)
        throw new Error(
          response.error ?? t("Could not load marketplace. Try refreshing the catalog."),
        );
      this.catalog = MarketplaceStateSchema.parse(response.moduleMarketplace);
      this.snapshot = ModuleStateSchema.parse(response.moduleState);
      if (input.action !== "list") {
        await settings.load();
        this.onSync?.();
      }
      if (input.action === "install") this.notice = t("Module installed. Turn it on to activate.");
      if (input.action === "addSource") this.catalogUrl = "";
      if (input.action === "list" && input.refresh) this.selected = null;
    } catch (cause) {
      this.error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      if (install) this.installing = false;
      else this.busy = false;
    }
  }
  async change(input: ModuleChange): Promise<boolean> {
    if (this.locked) return false;
    this.busy = true;
    this.error = "";
    this.notice = "";
    try {
      const response = await requestAgent({ type: "modules.change", ...input }, 60_000);
      if (!response.ok) throw new Error(response.error ?? t("Could not update module"));
      this.snapshot = ModuleStateSchema.parse(response.moduleState);
      await settings.load();
      this.onSync?.();
      if (input.operation === "install") {
        this.tab = "installed";
        this.notice = t("Module installed. Turn it on to activate.");
      }
      return true;
    } catch (cause) {
      this.error = cause instanceof Error ? cause.message : String(cause);
      return false;
    } finally {
      this.busy = false;
    }
  }
  async toggle(module: ModuleView, enabled: boolean): Promise<void> {
    await this.change({
      operation: "enable",
      path: module.path,
      enabled,
      ...(enabled ? { revision: module.revision } : {}),
    });
  }
  async pickAndInstall(): Promise<void> {
    if (this.locked) return;
    this.error = "";
    try {
      const folder = await pickModule();
      if (!folder) return;
      await this.change({ operation: "install", path: folder });
    } catch (cause) {
      this.error = cause instanceof Error ? cause.message : String(cause);
    }
  }
  async installFromDrop(files: FileList | readonly File[]): Promise<void> {
    if (this.locked) return;
    const paths = [...files]
      .map((file) => getDesktop()?.pathForFile?.(file) ?? "")
      .filter((path, index, all) => path.length > 0 && all.indexOf(path) === index);
    if (paths.length === 0) {
      this.error = t("Drop a local module folder from your computer.");
      return;
    }
    for (const path of paths) {
      const ok = await this.change({ operation: "install", path });
      if (!ok) break;
    }
  }
  async openFolder(path: string): Promise<void> {
    try {
      await revealPath(path);
    } catch (cause) {
      this.error = cause instanceof Error ? cause.message : String(cause);
    }
  }
}
