import type { ModuleCardItem } from "../../../../shared/agent-cards";
import { t } from "../i18n.svelte";
import { ModulesSettingsStore } from "../settings/modules.svelte";

/** One store for all module cards, so an install survives a card scrolling out of the thread. */
class ModuleCards {
  readonly store = new ModulesSettingsStore(() => {
    window.dispatchEvent(new Event("flecten.modules.changed"));
  });
  installing = $state("");
  errors = $state<Record<string, string>>({});

  entry(item: ModuleCardItem) {
    return this.store.catalog.entries.find(
      (entry) => entry.name === item.name && (!item.source || entry.source === item.source),
    );
  }

  refresh(): Promise<void> {
    return this.store.marketplace({ action: "list" });
  }

  /** The settings install path: the listed revision is installed, off until the user trusts it. */
  async install(item: ModuleCardItem): Promise<void> {
    if (this.store.locked || this.installing) return;
    const retry = this.errors[item.name] !== undefined;
    delete this.errors[item.name];
    this.installing = item.name;
    try {
      // After a failure the catalog is read again, so a changed listing is not retried stale.
      if (retry) await this.store.marketplace({ action: "list", refresh: true });
      const entry = this.entry(item);
      if (entry)
        await this.store.marketplace({
          action: "install",
          source: entry.source,
          name: entry.name,
          revision: entry.revision,
        });
      if (!this.store.snapshot.modules.some((module) => module.name === item.name))
        this.errors[item.name] = this.store.error || t("Not in a connected catalog");
    } finally {
      this.installing = "";
    }
  }
}

export const moduleCards = new ModuleCards();
