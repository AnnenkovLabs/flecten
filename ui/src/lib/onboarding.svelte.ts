import { CHATGPT_PROVIDER_ID } from "../../../shared/chatgpt";
import {
  mergeCompletedOnboardingSteps,
  ONBOARDING_STEPS,
  type OnboardingStepId,
  pendingOnboardingSteps,
} from "../../../shared/onboarding";
import { cleanProviderBaseUrl } from "../../../shared/provider-url";
import type { ThemeId } from "../../../shared/theme";
import { chatgpt, mergeSignIn } from "./chatgpt.svelte";
import { requestAgent } from "./desktop";
import { t } from "./i18n.svelte";
import { formatModelName } from "./model-name";
import {
  applyCustomOnboardingProvider,
  FEATURED_PROVIDERS,
  hasConnectedProvider,
  isLocalUrl,
  pickDefaultModel,
} from "./onboarding-providers";
import { applyPreferences } from "./preferences.svelte";
import { testableProvider } from "./settings/provider-draft";
import { prepareSettingsForSave, providerIssue } from "./settings/validation";
import { clone, emptyProvider } from "./settings-utils";
import { setTheme, themeState } from "./theme.svelte";
import type {
  AgentEvent,
  AgentInfo,
  CatalogProviderInfo,
  DiscoverResult,
  HarnessSettings,
  ModelInfo,
  ProviderProtocol,
  ProviderSettings,
  ProviderTestResult,
} from "./types";

type Response = Extract<AgentEvent, { type: "response" }>;

export type { FeaturedProvider } from "./onboarding-providers";

export class OnboardingStore {
  steps = $state<OnboardingStepId[]>([...ONBOARDING_STEPS]);
  step = $state<OnboardingStepId>("provider");
  mode = $state<"catalog" | "custom">("catalog");
  loading = $state(false);
  saving = $state(false);
  error = $state("");
  config = $state<HarnessSettings | null>(null);
  baseline = $state<HarnessSettings | null>(null);
  info = $state<AgentInfo | null>(null);
  selectedProvider = $state("openai");
  selectedModel = $state("");
  selectedTheme = $state<ThemeId>(themeState.current);
  #initialTheme: ThemeId = themeState.current;
  loadingModels = $state(false);
  testing = $state(false);
  testResult = $state<ProviderTestResult | null>(null);
  skippedProvider = $state(false);
  #draftKeys = $state<Record<string, string>>({});
  #catalogDetails = $state<Record<string, CatalogProviderInfo>>({});

  get stepIndex(): number {
    const index = this.steps.indexOf(this.step);
    return Math.max(index, 0);
  }

  get hasMultipleSteps(): boolean {
    return this.steps.length > 1;
  }

  get canGoBack(): boolean {
    return this.stepIndex > 0;
  }

  get isLastStep(): boolean {
    return this.stepIndex >= this.steps.length - 1;
  }

  custom = $state({
    baseUrl: "",
    apiKey: "",
    protocol: "auto" as ProviderProtocol | "auto",
    model: "",
    discovering: false,
    discovered: null as DiscoverResult | null,
  });

  telemetryEnabled = $state(true);
  telemetryDiagnostics = $state(true);
  telemetryUsage = $state(true);
  telemetryCustomOpen = $state(true);

  get apiKey(): string {
    return this.#draftKeys[this.selectedProvider] ?? "";
  }

  set apiKey(value: string) {
    this.#draftKeys[this.selectedProvider] = value;
    this.testResult = null;
    this.error = "";
  }

  get activeProviderMeta(): {
    id: string;
    name: string;
    baseUrl: string;
    protocol: ProviderProtocol;
    apiKeyEnv?: string;
    keyPlaceholder: string;
    local: boolean;
    signIn: boolean;
  } {
    const id = this.selectedProvider;
    const featured = FEATURED_PROVIDERS.find((entry) => entry.id === id);
    const detail = this.#catalogDetails[id];
    const configured = this.config?.providers[id];
    const baseUrl = detail?.baseUrl ?? configured?.baseUrl ?? featured?.baseUrl ?? "";
    const protocol =
      detail?.protocol ?? configured?.protocol ?? featured?.protocol ?? "openai-chat";
    const apiKeyEnv = detail?.apiKeyEnv ?? configured?.apiKeyEnv ?? featured?.apiKeyEnv;
    return {
      id,
      name: detail?.name ?? configured?.name ?? featured?.name ?? formatModelName(id),
      baseUrl,
      protocol,
      ...(apiKeyEnv ? { apiKeyEnv } : {}),
      keyPlaceholder: featured?.keyPlaceholder ?? t("Paste your API key"),
      local: Boolean(featured?.local) || isLocalUrl(baseUrl),
      signIn: Boolean(configured?.signIn),
    };
  }

  get activeModels(): Array<{ value: string; label: string }> {
    const models = this.#modelsOf(this.selectedProvider);
    return Object.entries(models)
      .filter(([, model]) => !model.disabled)
      .map(([id, model]) => ({ value: id, label: model.name || formatModelName(id) }));
  }

  get customModels(): Array<{ value: string; label: string }> {
    const discovered = this.custom.discovered?.models ?? {};
    return Object.entries(discovered)
      .filter(([, model]) => !model.disabled)
      .map(([id, model]) => ({ value: id, label: model.name || formatModelName(id) }));
  }

  providerKeySource(id: string): "command" | "stored" | "env" | "none" {
    return this.info?.providers.find((entry) => entry.id === id)?.keySource ?? "none";
  }

  hasExistingKey(id: string): boolean {
    return Boolean(this.info?.providers.find((entry) => entry.id === id)?.apiKeySet);
  }

  get canContinueProvider(): boolean {
    if (this.loading || this.custom.discovering) return false;
    if (this.mode === "custom") {
      const cleaned = cleanProviderBaseUrl(this.custom.baseUrl);
      if (!cleaned.ok) return false;
      const hasDiscovered = Object.keys(this.custom.discovered?.models ?? {}).length > 0;
      return hasDiscovered || this.custom.model.trim().length > 0;
    }
    const meta = this.activeProviderMeta;
    if (meta.signIn) return chatgpt.state.accounts.some((entry) => entry.state !== "signed_out");
    return meta.local || this.apiKey.trim().length > 0 || this.hasExistingKey(meta.id);
  }

  get canTestProvider(): boolean {
    if (this.testing || this.loadingModels || !this.canContinueProvider) return false;
    return this.mode === "catalog" && this.selectedModel.trim().length > 0;
  }

  async load(options: { forceFull?: boolean } = {}): Promise<void> {
    this.loading = true;
    this.error = "";
    try {
      const settingsRes = await requestAgent<Response>({ type: "settings.get" });
      if (!settingsRes.settings) throw new Error(t("Could not load settings."));
      this.config = settingsRes.settings.config;
      this.baseline = clone(settingsRes.settings.config);
      this.info = settingsRes.settings.info;

      const telemetry = this.config.telemetry;
      const enabled = telemetry?.enabled ?? true;
      this.telemetryDiagnostics = enabled && (telemetry?.diagnostics ?? true);
      this.telemetryUsage = enabled && (telemetry?.usage ?? true);
      this.telemetryEnabled = this.telemetryDiagnostics || this.telemetryUsage;

      const alreadyConnected = hasConnectedProvider(this.config, this.info);
      const pending = pendingOnboardingSteps(this.config.onboarding, {
        providerConnected: alreadyConnected,
        forceFull: options.forceFull === true,
      });
      this.steps = pending.length > 0 ? pending : ["theme"];
      this.step = this.steps[0] ?? "theme";
      this.#initialTheme = themeState.current;
      this.selectedTheme = themeState.current;
      this.skippedProvider = !this.steps.includes("provider");
      if (!this.steps.includes("provider")) return;

      const withKey = this.info.providers.find(
        (entry) => entry.apiKeySet && FEATURED_PROVIDERS.some((item) => item.id === entry.id),
      );
      const initial =
        withKey?.id ??
        (this.config.providers[this.config.provider] ? this.config.provider : "openai");
      await this.selectProvider(initial);
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.loading = false;
    }
  }

  /** Signing in with ChatGPT saved a provider: take it and select it. */
  async adoptSignIn(fresh: NonNullable<Response["settings"]>): Promise<void> {
    if (!this.config || !this.baseline) return;
    mergeSignIn(this.config, this.baseline, fresh.config);
    this.info = fresh.info;
    this.mode = "catalog";
    await this.selectProvider(CHATGPT_PROVIDER_ID);
  }

  async selectProvider(id: string): Promise<void> {
    this.selectedProvider = id;
    this.error = "";
    this.testResult = null;
    const existing = this.#modelsOf(id);
    if (Object.keys(existing).length > 0) {
      this.selectedModel = pickDefaultModel(
        existing,
        this.config?.provider === id ? this.config.model : undefined,
      );
      return;
    }
    this.loadingModels = true;
    try {
      const response = await requestAgent<Response>({ type: "catalog.provider", id }, 30_000);
      if (response.provider) {
        this.#catalogDetails[id] = response.provider;
        if (this.selectedProvider === id) {
          this.selectedModel = pickDefaultModel(
            response.provider.models,
            this.config?.provider === id ? this.config.model : undefined,
          );
        }
      }
    } catch {
      // Offline or custom-only providers still allow typing a model or continuing.
    } finally {
      this.loadingModels = false;
    }
  }

  async testConnection(): Promise<void> {
    if (!this.canTestProvider || !this.config) return;
    const provider = this.#buildSelectedProvider();
    const model = this.selectedModel.trim();
    if (!provider || !model) return;
    this.testing = true;
    this.testResult = null;
    this.error = "";
    try {
      const draft = await requestAgent<Response>(
        {
          type: "provider.draft",
          provider: testableProvider(provider),
          ...(this.info?.providers.some((entry) => entry.id === this.selectedProvider)
            ? { providerId: this.selectedProvider }
            : {}),
        },
        30_000,
      );
      const token = (draft.result as unknown as { draftToken?: string } | undefined)?.draftToken;
      if (!token) throw new Error("draft provider token is missing");
      const response = await requestAgent<Response>(
        { type: "provider.test", draftToken: token, model },
        45_000,
      );
      this.testResult = (response.result as ProviderTestResult | undefined) ?? null;
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.testing = false;
    }
  }

  async discoverCustom(): Promise<void> {
    if (this.custom.discovering) return;
    const cleaned = cleanProviderBaseUrl(this.custom.baseUrl);
    const baseUrl = cleaned.ok ? cleaned.baseUrl : this.custom.baseUrl.trim();
    const fallbackProtocol =
      this.custom.protocol === "auto"
        ? ((cleaned.ok ? cleaned.hintedProtocol : undefined) ?? "openai-chat")
        : this.custom.protocol;
    const issue = providerIssue(emptyProvider(fallbackProtocol, baseUrl));
    if (issue) {
      this.error = issue;
      return;
    }
    this.custom.baseUrl = baseUrl;
    this.custom.discovering = true;
    this.custom.discovered = null;
    this.error = "";
    try {
      const response = await requestAgent<Response>(
        {
          type: "provider.discover",
          protocol: this.custom.protocol,
          baseUrl,
          ...(this.custom.apiKey.trim() ? { apiKey: this.custom.apiKey.trim() } : {}),
        },
        90_000,
      );
      const result = response.result as DiscoverResult | undefined;
      if (!result || Object.keys(result.models).length === 0) {
        throw new Error(t("No models returned. Enter a model ID below to continue."));
      }
      this.custom.discovered = result;
      this.custom.baseUrl = result.baseUrl;
      this.custom.model = pickDefaultModel(result.models);
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      this.custom.discovering = false;
    }
  }

  selectTheme(id: ThemeId, from?: Element): void {
    this.error = "";
    this.selectedTheme = id;
    setTheme(id, { persist: false, from });
  }

  revertTheme(): void {
    setTheme(this.#initialTheme, { persist: false });
    this.selectedTheme = this.#initialTheme;
  }

  nextStep(skipProvider = false): void {
    this.error = "";
    if (this.step === "provider") this.skippedProvider = skipProvider;
    const next = this.steps[this.stepIndex + 1];
    if (next) this.step = next;
  }

  prevStep(): void {
    this.error = "";
    const previous = this.steps[this.stepIndex - 1];
    if (previous) this.step = previous;
  }

  goToStep(target: OnboardingStepId): void {
    const index = this.steps.indexOf(target);
    if (index < 0 || index > this.stepIndex) return;
    this.error = "";
    this.step = target;
  }

  setTelemetryMaster(enabled: boolean): void {
    this.telemetryEnabled = enabled;
    this.telemetryDiagnostics = enabled;
    this.telemetryUsage = enabled;
  }

  setTelemetryCategory(kind: "diagnostics" | "usage", enabled: boolean): void {
    if (kind === "diagnostics") this.telemetryDiagnostics = enabled;
    else this.telemetryUsage = enabled;
    this.telemetryEnabled = this.telemetryDiagnostics || this.telemetryUsage;
  }

  async finish(): Promise<boolean> {
    if (this.saving) return false;
    this.saving = true;
    this.error = "";
    try {
      if (!this.config) await this.load();
      if (!this.config) throw new Error(t("Could not load settings."));
      const next = clone(this.config);
      const completedSteps = mergeCompletedOnboardingSteps(this.config.onboarding, this.steps, {
        includeSkippedProvider: this.skippedProvider,
      });
      next.onboarding = { completed: true, completedSteps };
      if (this.steps.includes("telemetry")) {
        next.telemetry = {
          enabled: this.telemetryEnabled,
          diagnostics: this.telemetryDiagnostics,
          usage: this.telemetryUsage,
          ...(next.telemetry?.endpoint ? { endpoint: next.telemetry.endpoint } : {}),
        };
      }
      if (this.steps.includes("provider") && !this.skippedProvider) {
        this.#applyProviderSelection(next);
      }
      if (this.steps.includes("theme")) {
        setTheme(this.selectedTheme, { persist: true });
        this.#initialTheme = this.selectedTheme;
      }
      const { config } = prepareSettingsForSave(next, this.baseline);
      const response = await requestAgent<Response>(
        {
          type: "settings.save",
          config,
          ...(this.baseline ? { baseline: this.baseline } : {}),
        },
        60_000,
      );
      if (response.info) {
        this.info = response.info;
        applyPreferences(response.info.ui);
      }
      return true;
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
      return false;
    } finally {
      this.saving = false;
    }
  }

  #modelsOf(id: string): Record<string, ModelInfo> {
    return this.#catalogDetails[id]?.models ?? this.config?.providers[id]?.models ?? {};
  }

  #buildSelectedProvider(): ProviderSettings | null {
    const meta = this.activeProviderMeta;
    if (!meta.baseUrl) return null;
    const catalogProvider = this.#catalogDetails[meta.id];
    const configured = this.config?.providers[meta.id];
    const base = configured
      ? clone(configured)
      : {
          ...emptyProvider(meta.protocol, meta.baseUrl),
          name: meta.name,
          ...(meta.apiKeyEnv ? { apiKeyEnv: meta.apiKeyEnv } : {}),
        };
    if (
      catalogProvider?.protocolBaseUrls &&
      Object.keys(catalogProvider.protocolBaseUrls).length > 0
    ) {
      base.protocolBaseUrls = { ...catalogProvider.protocolBaseUrls, ...base.protocolBaseUrls };
    }
    const models = this.#modelsOf(meta.id);
    if (Object.keys(models).length > 0 && Object.keys(base.models).length === 0) {
      base.models = clone(models);
      base.modelMetadataBaseline = clone(models);
    }
    const key = this.apiKey.trim();
    if (key) base.apiKey = key;
    return base;
  }

  #applyProviderSelection(target: HarnessSettings): void {
    if (this.mode === "custom") {
      applyCustomOnboardingProvider(target, this.custom);
      return;
    }
    const built = this.#buildSelectedProvider();
    if (!built) return;
    const id = this.selectedProvider;
    const model = this.selectedModel.trim() || pickDefaultModel(built.models);
    if (model && !built.models[model]) {
      built.models[model] = { name: formatModelName(model), tools: true };
    }
    target.providers[id] = built;
    target.provider = id;
    if (model) target.model = model;
  }
}
