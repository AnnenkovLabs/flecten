<script lang="ts">
  import {
    type WebSearchProviderConfig,
    type WebSearchProviderId,
    webSearchProviderMeta,
    webSearchSecretKey,
  } from "../../../../shared/web-search";
  import { tabKeydown } from "../../lib/settings/navigation";
  import { settingsSection } from "../../lib/motion";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { apiKeyPrivacy } from "../../lib/twin/privacy.svelte";
  import {
    ensureWebSearchConfig,
    ensureWebSearchProviderEntry,
    isValidEnvVarName,
    toggleWebSearchKeyClear,
    webSearchInfoOf,
    webSearchKeyState,
    webSearchUrlError,
  } from "../../lib/settings/web-search";
  import Icon from "../Icon.svelte";
  import ProviderHeaders from "../ProviderHeaders.svelte";
  import WebSearchGlyph from "./WebSearchGlyph.svelte";
  import WebSearchProviderFields from "./WebSearchProviderFields.svelte";
  import WebSearchSettingsTab from "./WebSearchSettingsTab.svelte";
  import WebSearchTestBox from "./WebSearchTestBox.svelte";

  const uid = $props.id();
  let tab = $state<"connection" | "settings">("connection");
  let confirmClear = $state(false);
  let showKey = $state(false);
  let lastProviderId = "";

  const id = $derived<WebSearchProviderId>(settings.selectedSearchProvider);
  const meta = $derived(webSearchProviderMeta(id));
  const entry = $derived<WebSearchProviderConfig>(
    settings.settings?.webSearch?.providers[id] ?? { headers: {} },
  );
  const isActive = $derived((settings.settings?.webSearch?.provider ?? "duckduckgo") === id);
  const info = $derived(webSearchInfoOf(settings.info, id));
  const keyState = $derived(webSearchKeyState(settings.settings, settings.info, id, settings.clearApiKeys));
  const clearing = $derived(settings.clearApiKeys.includes(webSearchSecretKey(id)));
  const urlError = $derived(webSearchUrlError(entry.baseUrl, meta.requiresBaseUrl && isActive));
  const envName = $derived(entry.apiKeyEnv?.trim() || meta.defaultApiKeyEnv || "");
  const envError = $derived(
    entry.apiKeyEnv?.trim() && !isValidEnvVarName(entry.apiKeyEnv.trim())
      ? t("Variable name: Latin letters, numbers, and underscores.")
      : "",
  );
  const storage = $derived(
    settings.info?.secretBackend === "keychain" ? t("system credential store") : t("secrets.json file"),
  );

  const caps = $derived.by(() => {
    const list: string[] = [];
    if (meta.options.includeAnswer === "ai" || meta.options.mode === "perplexity" || meta.options.mode === "linkup" || meta.options.mode === "kagi") {
      list.push(t("AI answer"));
    }
    if (meta.options.depth?.includes("deep") || meta.options.mode === "exa" || meta.options.mode === "parallel") {
      list.push(t("Deep search"));
    }
    if (meta.agentHints.includes("freshness")) list.push(t("Freshness"));
    if (meta.agentHints.includes("domainFilter")) list.push(t("Domain filters"));
    if (meta.options.includeContent) list.push(t("Page excerpts"));
    if (meta.authMode === "none") list.push(t("No key needed"));
    return list;
  });

  const keySourceLabel = $derived.by(() => {
    if (info?.keySource === "env" && info.envConfigured) {
      return t("Source: variable {0}. It takes priority over the saved key.", [info.envConfigured]);
    }
    if (entry.apiKey) return t("New key. It will be saved in {0}.", [storage]);
    if (clearing) return t("The key will be deleted when you save.");
    if (keyState === "set") {
      return envName
        ? t("Source: {0}. Variable {1} is not currently set.", [storage, envName])
        : t("Key set: {0}.", [storage]);
    }
    if (meta.authMode === "optional") return t("Optional key. Works without a key or with a higher-rate key.");
    if (envName) return t("Waiting for variable {0}.", [envName]);
    return t("No key set.");
  });

  $effect(() => {
    if (id === lastProviderId) return;
    lastProviderId = id;
    confirmClear = false;
    showKey = false;
  });

  function mutateEntry(fn: (target: WebSearchProviderConfig) => void): void {
    if (!settings.settings) return;
    fn(ensureWebSearchProviderEntry(settings.settings, id));
  }

  function setActiveProvider(): void {
    if (!settings.settings) return;
    ensureWebSearchConfig(settings.settings).provider = id;
  }

  function toggleClear(): void {
    settings.clearApiKeys = toggleWebSearchKeyClear(settings.settings, settings.clearApiKeys, id);
  }

  function updateApiKey(value: string): void {
    mutateEntry((target) => {
      if (value) target.apiKey = value;
      else delete target.apiKey;
    });
    if (clearing) toggleClear();
    confirmClear = false;
  }
</script>

<section class="ws-editor" aria-label={t("Web search settings")}>
  <header class="ws-head">
    <div class="ws-head-main">
      <WebSearchGlyph id={meta.id} size={30} />
      <div class="ws-head-copy">
        <div class="ws-head-title-row">
          <h2>{meta.name}</h2>
          <span class="ws-cat-pill" class:ws-cat-pill--ai={meta.category === "ai"}>
            {meta.category === "ai" ? t("AI search") : t("Web search")}
          </span>
          {#if isActive}<span class="ws-cat-pill ws-cat-pill--ai">{t("Active")}</span>{/if}
        </div>
        {#if caps.length > 0}
          <div class="ws-caps">
            {#each caps as cap (cap)}<span class="ws-cap">{cap}</span>{/each}
          </div>
        {/if}
      </div>
    </div>

    {#if !isActive}
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={setActiveProvider}>
        <Icon name="check" size={13} /> {t("Set as active")}
      </button>
    {/if}
  </header>

  <div class="ws-tabs" role="tablist" aria-label={t("Search provider sections")}>
    <button
      class="ws-tab" class:is-on={tab === "connection"} type="button" role="tab"
      id={`${uid}-connection`} aria-controls={`${uid}-panel`}
      aria-selected={tab === "connection"} tabindex={tab === "connection" ? 0 : -1}
      onkeydown={tabKeydown} onclick={() => (tab = "connection")}
    >
      {t("Connection")}
    </button>
    <button
      class="ws-tab" class:is-on={tab === "settings"} type="button" role="tab"
      id={`${uid}-settings`} aria-controls={`${uid}-panel`}
      aria-selected={tab === "settings"} tabindex={tab === "settings" ? 0 : -1}
      onkeydown={tabKeydown} onclick={() => (tab = "settings")}
    >
      {t("Search options")}
    </button>
  </div>

  <div role="tabpanel" id={`${uid}-panel`} aria-labelledby={`${uid}-${tab}`} use:settingsSection={tab}>
  {#if tab === "connection"}
    <div class="ws-panel">
      <div class="ws-fields">
        {#if meta.authMode !== "none"}
          <div class="st-field ws-span-2">
            <span class="st-label">{t("API key")}</span>
            <div style="display:flex;align-items:center;gap:8px">
              <div class="st-secret-wrap" use:apiKeyPrivacy={showKey}>
                <input
                  class="st-input"
                  type={showKey ? "text" : "password"}
                  aria-label={t("API key for {0}", [meta.name])}
                  value={entry.apiKey ?? ""}
                  oninput={(e) => updateApiKey(e.currentTarget.value)}
                  placeholder={clearing ? t("key will be deleted") : keyState === "set" ? t("key saved, enter a new one") : keyState === "new" ? t("new key") : meta.authMode === "optional" ? t("optional") : t("not set")}
                  autocomplete="off"
                  spellcheck="false"
                />
                <button
                  class="st-secret-eye"
                  type="button"
                  aria-label={showKey ? t("Hide API key") : t("Show API key")}
                  aria-pressed={showKey}
                  onclick={() => { showKey = !showKey; }}
                >
                  <Icon name={showKey ? "eye-off" : "eye"} size={14} />
                </button>
              </div>
              {#if keyState === "set" || keyState === "new" || clearing}
                <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => { if (clearing) { toggleClear(); confirmClear = false; } else confirmClear = true; }}>
                  {clearing ? t("Keep") : t("Delete")}
                </button>
              {/if}
            </div>
            <span class="st-hint" style="display:inline-flex;align-items:center;gap:6px">
              <Icon name="key" size={12} /> {keySourceLabel}
            </span>
            {#if confirmClear}
              <div class="st-confirm" role="alert">
                <span>{t("Delete the saved key for “{0}”?", [meta.name])}</span>
                <div class="st-confirm-actions">
                  <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (confirmClear = false)}>{t("Cancel")}</button>
                  <button class="st-btn st-btn--danger st-btn--sm" type="button" onclick={() => { if (!clearing) toggleClear(); confirmClear = false; }}>{t("Delete key")}</button>
                </div>
              </div>
            {/if}
          </div>

          <label class="st-field">
            <span class="st-label">{t("Environment variable")}</span>
            <input
              class="st-input"
              value={entry.apiKeyEnv ?? ""}
              placeholder={meta.defaultApiKeyEnv ?? "SEARCH_API_KEY"}
              spellcheck="false"
              aria-invalid={envError ? "true" : undefined}
              oninput={(e) => {
                const v = e.currentTarget.value.trim();
                mutateEntry((t) => { if (v) t.apiKeyEnv = v; else delete t.apiKeyEnv; });
              }}
            />
            {#if envError}<span class="st-error">{envError}</span>{/if}
          </label>
        {/if}

        <label class="st-field" class:ws-span-2={meta.authMode === "none"}>
          <span class="st-label">{t("API URL")}</span>
          <input
            class="st-input"
            value={entry.baseUrl ?? ""}
            placeholder={meta.defaultBaseUrl || "https://searx.example.com"}
            spellcheck="false"
            aria-invalid={urlError ? "true" : undefined}
            oninput={(e) => {
              const v = e.currentTarget.value.trim();
              mutateEntry((t) => { if (v) t.baseUrl = v; else delete t.baseUrl; });
            }}
          />
          {#if urlError}<span class="st-error">{urlError}</span>{/if}
        </label>

        <WebSearchProviderFields {id} {entry} mutate={mutateEntry} />

        <label class="st-field ws-span-2">
          <span class="st-label">{t("Proxy")}</span>
          <input
            class="st-input"
            value={entry.proxy ?? ""}
            placeholder="http://127.0.0.1:8080"
            spellcheck="false"
            oninput={(e) => {
              const v = e.currentTarget.value.trim();
              mutateEntry((t) => { if (v) t.proxy = v; else delete t.proxy; });
            }}
          />
        </label>
      </div>

      <details class="st-details">
        <summary>
          <span class="st-title">{t("API headers")}</span>
          <span class="st-status-meta">{Object.keys(entry.headers ?? {}).length}</span>
          <Icon name="chevron-down" size={15} class="st-chevron" />
        </summary>
        <div class="st-details-body">
          <ProviderHeaders provider={entry} providerId={`ws:${id}`} />
        </div>
      </details>

      <WebSearchTestBox providerId={id} disabled={Boolean(urlError)} />
    </div>
  {:else}
    <WebSearchSettingsTab {id} {meta} {entry} mutate={mutateEntry} />
  {/if}
  </div>
</section>
