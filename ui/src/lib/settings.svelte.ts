import type { TerminalProfile } from "../../../shared/terminal";
import type { WebSearchProviderId } from "../../../shared/web-search";
import { onAgentEvent, requestAgent, sendAgent } from "./desktop";
import { modelsCount } from "./format";
import { t } from "./i18n.svelte";
import { formatModelName } from "./model-name";
import type { ApprovalDecision, ApprovalView } from "./permissions";
import { applyPreferences } from "./preferences.svelte";
import { browser } from "./remote/state.svelte";
import { answerAllApprovals, approvalViews, respondApproval } from "./settings/approvals";
import { addCustomProvider } from "./settings/provider-add";
import { actualizeProvider, probeKey, probeModel, testProvider } from "./settings/provider-checks";
import { activateIfNeeded, mergeModels, providerWithBaseUrl } from "./settings/provider-draft";
import {
  inspectChangedProviders,
  ProviderProtectionDraft,
} from "./settings/provider-protection.svelte";
import { firstModelIssue, prepareSettingsForSave, settingsIssue } from "./settings/validation";
import {
  clone,
  emptyProvider,
  filterCatalog,
  filterProviders,
  saveBlocker,
  settingsDirty,
} from "./settings-utils";
import type {
  AgentEvent,
  AgentInfo,
  CatalogStatus,
  CatalogSummary,
  DiscoverResult,
  HarnessSettings,
  ModelInfo,
  ProbeResult,
  ProviderActualizeResult,
  ProviderInfo,
  ProviderProtocol,
  ProviderSettings,
  ProviderTestResult,
} from "./types";

type Response = Extract<AgentEvent, { type: "response" }>;

export class SettingsStore {
  protection = new ProviderProtectionDraft();
  open = $state(false);
  onboardingOpen = $state(false);
  loading = $state(false);
  saving = $state(false);
  /** Tasks running now; their next run takes saved settings. */
  runningTasks = $state(0);
  #running = new Set<string>();
  error = $state("");
  notice = $state("");
  settings = $state<HarnessSettings | null>(null);
  baseline = $state<HarnessSettings | null>(null);
  subagentRoles = $state<{ id: string; name: string; description: string }[]>([]);
  terminalProfiles = $state<TerminalProfile[]>([]);
  info = $state<AgentInfo | null>(null);
  catalog = $state<CatalogSummary[]>([]);
  catalogLoading = $state(false);
  selected = $state<string | null>(null);
  search = $state("");
  requestedSection = $state<import("./settings/sections").SettingsSectionId | null>(null);
  /** The page on screen, for the agent's view of the window. */
  activeSection = $state<import("./settings/sections").SettingsSectionId>("general");
  providerTab = $state<"models" | "search">("models");
  selectedSearchProvider = $state<WebSearchProviderId>("tavily");
  searchProviderQuery = $state("");
  testingSearch = $state(false);
  providerSearch = $state("");
  addOpen = $state(false);
  addMode = $state<"ready" | "custom">("ready");
  catalogSearch = $state("");
  discovering = $state(false);
  discoverResult = $state<DiscoverResult | null>(null);
  testing = $state(false);
  testResult = $state<ProviderTestResult | null>(null);
  probeResults = $state<Record<string, ProbeResult | "loading">>({});
  catalogStatus = $state<CatalogStatus | null>(null);
  syncing = $state(false);
  actualizing = $state(false);
  actualizeResult = $state<ProviderActualizeResult | null>(null);
  clearApiKeys = $state<string[]>([]);
  custom = $state({
    protocol: "auto" as ProviderProtocol | "auto",
    baseUrl: "",
    apiKey: "",
    checkConnection: true,
  });

  get dirty(): boolean {
    return settingsDirty(this.settings, this.baseline);
  }

  get approvals(): ApprovalView[] {
    return approvalViews(this.info);
  }

  respondApproval(id: string, decision: ApprovalDecision, feedback?: string): Promise<void> {
    return respondApproval(this, id, decision, feedback);
  }

  allowAllApprovals(ids?: string[]): Promise<void> {
    return answerAllApprovals(this, "approval.allowAll", ids);
  }

  denyAllApprovals(ids?: string[]): Promise<void> {
    return answerAllApprovals(this, "approval.denyAll", ids);
  }

  get validationIssue(): string {
    const config = this.settings;
    if (!config) return "";
    return settingsIssue(config);
  }

  get modelWarning(): string {
    const config = this.settings;
    if (!config) return "";
    return firstModelIssue(config);
  }

  get canSave(): boolean {
    return (
      Boolean(this.settings) &&
      this.dirty &&
      !this.saving &&
      !this.loading &&
      !this.discovering &&
      !this.protection.pending &&
      this.validationIssue === ""
    );
  }

  get provider(): ProviderSettings | null {
    return this.settings && this.selected ? (this.settings.providers[this.selected] ?? null) : null;
  }

  get selectedInfo(): ProviderInfo | undefined {
    return this.info?.providers.find((entry) => entry.id === this.selected);
  }

  get models(): Array<{ id: string; model: ModelInfo }> {
    const provider = this.provider;
    if (!provider) return [];
    return Object.entries(provider.models).map(([id, model]) => ({ id, model }));
  }

  get filteredProviders(): Array<{ id: string; provider: ProviderSettings; active: boolean }> {
    return this.settings ? filterProviders(this.settings, this.providerSearch) : [];
  }

  get filteredCatalog(): CatalogSummary[] {
    return filterCatalog(this.catalog, this.catalogSearch);
  }

  keyState(providerId: string): "set" | "new" | "none" | "command" {
    const provider = this.settings?.providers[providerId];
    if (provider?.auth?.command) return "command";
    if (provider?.apiKey) return "new";
    if (this.info?.providers.find((entry) => entry.id === providerId)?.apiKeySet) return "set";
    return "none";
  }

  probeKey(providerId: string, modelId: string): string {
    return probeKey(providerId, modelId);
  }

  async openPanel(section?: import("./settings/sections").SettingsSectionId): Promise<void> {
    this.requestedSection = section ?? null;
    this.open = true;
    this.error = "";
    this.search = "";
    this.providerSearch = "";
    if (browser && window.innerWidth < 720) return;
    sendAgent({ type: "status" });
    await this.load();
  }

  close(): void {
    if (this.protection.pending) return;
    this.open = false;
    this.addOpen = false;
    this.testResult = null;
    this.search = "";
    this.providerSearch = "";
  }

  reopenOnboarding(): void {
    if (this.protection.pending) return;
    this.close();
    this.onboardingOpen = true;
  }

  discard(): void {
    if (this.protection.pending) return;
    if (this.baseline) this.settings = clone(this.baseline);
    this.clearApiKeys = [];
    this.error = "";
    this.notice = "";
  }

  trackActivity(event: AgentEvent): void {
    if (event.type === "status") {
      const running = (event.sessions ?? []).filter((entry) => entry.running);
      this.#running = new Set(running.map((entry) => entry.sessionId));
      const { type: _type, ...info } = event;
      this.info = { ...(this.info ?? (info as AgentInfo)), ...info } as AgentInfo;
    } else if (event.type === "approval.requested" || event.type === "approval.resolved") {
      sendAgent({ type: "status" });
    } else if (event.type === "session.started") this.#running.add(event.sessionId);
    else if (event.type === "session.finished") this.#running.delete(event.sessionId);
    else if (event.type === "agent.exit") this.#running.clear();
    else return;
    this.runningTasks = this.#running.size;
  }

  async load(): Promise<void> {
    this.loading = true;
    this.error = "";
    try {
      const response = await requestAgent<Response>({ type: "settings.get" });
      if (!response.settings) throw new Error("settings are missing in the response");
      this.settings = response.settings.config;
      this.baseline = clone(response.settings.config);
      this.subagentRoles = response.settings.subagentRoles ?? [];
      this.terminalProfiles = response.settings.terminalProfiles ?? [];
      this.info = {
        ...response.settings.info,
        ...(this.info?.approvals ? { approvals: this.info.approvals } : {}),
        ...(this.info?.sessions ? { sessions: this.info.sessions } : {}),
      };
      if (!this.selected || !this.settings.providers[this.selected]) {
        this.selected = this.settings.provider;
      }
      if (this.settings.webSearch?.provider) {
        this.selectedSearchProvider = this.settings.webSearch.provider;
      }
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.loading = false;
    }
  }

  async loadCatalogStatus(): Promise<void> {
    try {
      const response = await requestAgent<Response>({ type: "catalog.status" }, 60_000);
      this.catalogStatus = response.status ?? null;
    } catch {
      this.catalogStatus = null;
    }
  }

  async syncCatalog(): Promise<void> {
    if (this.syncing) return;
    this.syncing = true;
    this.error = "";
    try {
      const response = await requestAgent<Response>({ type: "catalog.sync" }, 90_000);
      this.catalogStatus = response.status ?? null;
      this.catalog = [];
      await this.loadCatalog();
      this.notice = t("Catalog updated");
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.syncing = false;
    }
  }

  async loadCatalog(): Promise<void> {
    if (this.catalogLoading) return;
    this.catalogLoading = true;
    try {
      const response = await requestAgent<Response>({ type: "catalog.list" }, 60_000);
      this.catalog = response.providers ?? [];
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.catalogLoading = false;
    }
  }

  select(id: string): void {
    this.selected = id;
    this.testResult = null;
  }

  async addReady(id: string): Promise<void> {
    if (!this.settings) return;
    const existing = this.settings.providers[id];
    if (existing) {
      this.selected = id;
      this.addOpen = false;
      return;
    }
    this.discovering = true;
    this.error = "";
    try {
      const response = await requestAgent<Response>({ type: "catalog.provider", id }, 60_000);
      const provider = response.provider;
      if (!provider) throw new Error("catalog provider is missing");
      const sameUrl = providerWithBaseUrl(this.settings, provider.baseUrl);
      const current = sameUrl ? this.settings.providers[sameUrl] : undefined;
      const protection = await this.protection.inspect(provider.baseUrl, current?.protection);
      if (sameUrl && current) {
        if (protection) current.protection = protection;
        if (provider.protocolBaseUrls && Object.keys(provider.protocolBaseUrls).length > 0) {
          current.protocolBaseUrls = { ...current.protocolBaseUrls, ...provider.protocolBaseUrls };
        }
        this.notice = mergeModels(current, provider.models as Record<string, ModelInfo>, sameUrl);
        this.#added(sameUrl);
        return;
      }
      this.settings.providers[id] = {
        ...emptyProvider(provider.protocol, provider.baseUrl),
        name: provider.name,
        ...(provider.protocolBaseUrls && Object.keys(provider.protocolBaseUrls).length > 0
          ? { protocolBaseUrls: clone(provider.protocolBaseUrls) }
          : {}),
        ...(protection ? { protection } : {}),
        ...(provider.apiKeyEnv ? { apiKeyEnv: provider.apiKeyEnv } : {}),
        models: clone(provider.models) as Record<string, ModelInfo>,
        modelMetadataBaseline: clone(provider.models) as Record<string, ModelInfo>,
      };
      this.#added(id);
      this.notice = t("Added {0}: {1}", [
        provider.name,
        modelsCount(Object.keys(provider.models).length),
      ]);
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.discovering = false;
    }
  }

  async discover(): Promise<void> {
    const checkConnection = this.custom.checkConnection;
    const id = await addCustomProvider(this);
    if (!id) return;
    this.#added(id);
    this.custom.apiKey = "";
    this.custom.baseUrl = "";
    this.custom.protocol = "auto";
    this.custom.checkConnection = true;
    if (checkConnection) void this.test(id);
  }

  /** A provider joined the draft: select it and close the add dialog. */
  #added(id: string): void {
    if (!this.settings) return;
    activateIfNeeded(this.settings, id);
    this.selected = id;
    this.addOpen = false;
  }

  actualizeProvider(id: string): Promise<void> {
    return actualizeProvider(this, id);
  }

  probe(providerId: string, modelId: string): Promise<void> {
    return probeModel(this, providerId, modelId);
  }

  async save(): Promise<void> {
    if (!this.settings) return;
    const blocked = saveBlocker({
      saving: this.saving,
      dirty: this.dirty,
    });
    if (blocked) {
      this.error = blocked;
      return;
    }
    if (this.validationIssue) {
      this.error = this.validationIssue;
      return;
    }
    const active = this.settings.providers[this.settings.provider];
    if (!active) {
      this.error = t("Select an active provider");
      return;
    }
    if (!this.settings.model || !active.models[this.settings.model]) {
      const first = Object.keys(active.models)[0];
      if (!first) {
        this.error = t("The active provider has no models");
        return;
      }
      this.settings.model = first;
    }
    this.saving = true;
    this.error = "";
    this.notice = "";
    try {
      await inspectChangedProviders(this);
      const { config, skippedModels } = prepareSettingsForSave(this.settings, this.baseline);
      const response = await requestAgent<Response>(
        {
          type: "settings.save",
          config,
          ...(this.baseline ? { baseline: this.baseline } : {}),
          ...(this.clearApiKeys.length > 0 ? { clearApiKeys: [...this.clearApiKeys] } : {}),
        },
        60_000,
      );
      if (response.info) {
        this.info = response.info;
        applyPreferences(response.info.ui);
      }
      this.clearApiKeys = [];
      await this.load();
      this.notice =
        skippedModels.length > 0
          ? t("Saved. Invalid model settings were not applied: {0}", [skippedModels.join(", ")])
          : t("Saved");
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.saving = false;
    }
  }

  async setActive(providerId: string, modelId: string): Promise<void> {
    if (!this.settings) return;
    this.settings.provider = providerId;
    this.settings.model = modelId;
    await this.save();
  }

  removeProvider(id: string): void {
    if (!this.settings) return;
    const ids = Object.keys(this.settings.providers);
    if (ids.length <= 1) {
      this.error = t("Cannot delete the last provider");
      return;
    }
    delete this.settings.providers[id];
    this.clearApiKeys = this.clearApiKeys.filter((entry) => entry !== id);
    if (this.selected === id) {
      this.selected = Object.keys(this.settings.providers)[0] ?? null;
    }
    if (this.settings.provider === id) {
      this.settings.provider = this.selected ?? "";
      const models = this.selected
        ? Object.keys(this.settings.providers[this.selected]?.models ?? {})
        : [];
      this.settings.model = models[0] ?? "";
    }
  }

  toggleClearKey(id: string): void {
    this.clearApiKeys = this.clearApiKeys.includes(id)
      ? this.clearApiKeys.filter((entry) => entry !== id)
      : [...this.clearApiKeys, id];
    const provider = this.settings?.providers[id];
    if (provider && this.clearApiKeys.includes(id)) delete provider.apiKey;
  }

  removeModel(providerId: string, modelId: string): void {
    const provider = this.settings?.providers[providerId];
    if (!provider) return;
    if (Object.keys(provider.models).length <= 1) {
      this.error = t("Cannot delete the provider's last model");
      return;
    }
    delete provider.models[modelId];
    if (this.settings?.provider === providerId && this.settings.model === modelId) {
      this.settings.model = Object.keys(provider.models)[0] ?? "";
    }
  }

  applyName(providerId: string, modelId: string): void {
    const model = this.settings?.providers[providerId]?.models[modelId];
    if (model) model.name = formatModelName(modelId);
  }

  test(providerId: string, modelId?: string): Promise<void> {
    return testProvider(this, providerId, modelId);
  }
}

export const settings = new SettingsStore();
if (typeof window !== "undefined") {
  onAgentEvent((event) => settings.trackActivity(event));
}
