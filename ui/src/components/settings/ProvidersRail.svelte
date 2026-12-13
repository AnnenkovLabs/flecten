<script lang="ts">
  import { WEB_SEARCH_PROVIDERS, type WebSearchProviderId } from "../../../../shared/web-search";
  import { countLabel, formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import { formatModelName } from "../../lib/model-name";
  import { settings } from "../../lib/settings.svelte";
  import { filterWebSearchProviders, webSearchStatusLabel } from "../../lib/settings/web-search";
  import Icon from "../Icon.svelte";
  import ProviderGlyph from "../ProviderGlyph.svelte";
  import WebSearchGlyph from "./WebSearchGlyph.svelte";
  import "./web-search-settings.css";

  let { onBack, backLabel }: { onBack: () => void; backLabel?: string } = $props();

  const config = $derived(settings.settings);
  const providerCount = $derived(Object.keys(config?.providers ?? {}).length);
  const activeSearchId = $derived<WebSearchProviderId>(config?.webSearch?.provider ?? "duckduckgo");
  const aiSearchProviders = $derived(filterWebSearchProviders(settings.searchProviderQuery, "ai"));
  const webSearchProviders = $derived(filterWebSearchProviders(settings.searchProviderQuery, "web"));

  function modelCountLabel(count: number): string {
    return count === 0 ? t("No models") : `${countLabel(count, "model")}`;
  }

  function searchMetaLabel(id: WebSearchProviderId): string {
    if (id === activeSearchId) return t("Active");
    return webSearchStatusLabel(id, config, settings.info, settings.clearApiKeys);
  }

  function onProviderKeydown(event: KeyboardEvent, providerId: string): void {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const rows = Array.from(document.querySelectorAll<HTMLButtonElement>(".provider-row[data-provider-id]"));
    const index = rows.findIndex((row) => row.dataset.providerId === providerId);
    if (index < 0) return;
    const next =
      event.key === "ArrowDown"
        ? Math.min(index + 1, rows.length - 1)
        : event.key === "ArrowUp"
          ? Math.max(index - 1, 0)
          : event.key === "Home"
            ? 0
            : rows.length - 1;
    const target = rows[next];
    if (!target) return;
    event.preventDefault();
    target.focus();
    if (target.dataset.providerId) settings.select(target.dataset.providerId);
  }

  function onSearchKeydown(event: KeyboardEvent, searchId: WebSearchProviderId): void {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const rows = Array.from(document.querySelectorAll<HTMLButtonElement>(".provider-row[data-search-id]"));
    const index = rows.findIndex((row) => row.dataset.searchId === searchId);
    if (index < 0) return;
    const next =
      event.key === "ArrowDown"
        ? Math.min(index + 1, rows.length - 1)
        : event.key === "ArrowUp"
          ? Math.max(index - 1, 0)
          : event.key === "Home"
            ? 0
            : rows.length - 1;
    const target = rows[next];
    if (!target) return;
    event.preventDefault();
    target.focus();
    const id = target.dataset.searchId as WebSearchProviderId | undefined;
    if (id) settings.selectedSearchProvider = id;
  }
</script>

<button class="rail-back" type="button" onclick={onBack}>
  <Icon name="chevron-right" size={14} class="back-icon" /> {backLabel || t("Previous")}
</button>

<nav class="provider-mode-tabs" aria-label={t("Provider type")}>
  <button
    class="provider-mode-tab"
    class:current={settings.providerTab === "models"}
    aria-pressed={settings.providerTab === "models"}
    type="button"
    onclick={() => (settings.providerTab = "models")}
  >
    <span>{t("Model providers")}</span>
    {#if config}<span class="provider-mode-count" aria-hidden="true">{formatNumber(providerCount)}</span>{/if}
  </button>
  <button
    class="provider-mode-tab"
    class:current={settings.providerTab === "search"}
    aria-pressed={settings.providerTab === "search"}
    type="button"
    onclick={() => (settings.providerTab = "search")}
  >
    <span>{t("Web search")}</span>
    <span class="provider-mode-count" aria-hidden="true">{formatNumber(WEB_SEARCH_PROVIDERS.length)}</span>
  </button>
</nav>

{#if settings.providerTab === "models"}
  <div class="rail-head">
    <div class="rail-title">
      <span>{t("Providers")}</span>
      {#if config}<span class="st-count">{formatNumber(providerCount)}</span>{/if}
    </div>
    <button
      class="st-btn st-btn--quiet st-btn--sm"
      type="button"
      disabled={settings.loading || !config || settings.discovering}
      onclick={() => {
        settings.addOpen = true;
        if (settings.catalog.length === 0) void settings.loadCatalog();
        settings.addMode = "ready";
        settings.error = "";
      }}
    >
      <Icon name="plus" size={14} /> {t("Add")}
    </button>
  </div>

  <label class="st-search provider-search">
    <Icon name="search" size={14} />
    <input
      bind:value={settings.providerSearch}
      placeholder={t("Search providers")}
      aria-label={t("Search providers")}
      onkeydown={(event) => {
        if (event.key === "Escape" && settings.providerSearch.length > 0) {
          event.preventDefault();
          event.stopPropagation();
          settings.providerSearch = "";
        }
      }}
    />
    {#if settings.providerSearch.length > 0}
      <button
        class="st-search-clear"
        type="button"
        aria-label={t("Clear search")}
        onclick={() => (settings.providerSearch = "")}
      >
        <Icon name="x" size={12} />
      </button>
    {/if}
  </label>

  <div class="provider-list">
    {#if !config}
      {#if settings.loading}
        {#each [0, 1, 2] as row (row)}
          <div class="rail-skeleton" aria-hidden="true">
            <span class="skel skel-dot"></span>
            <span class="skel-lines">
              <span class="skel skel-line"></span>
              <span class="skel skel-line skel-line--short"></span>
            </span>
          </div>
        {/each}
      {:else if settings.error}
        <div class="st-empty">{t("List unavailable.")}</div>
      {/if}
    {:else}
      {#each settings.filteredProviders as entry (entry.id)}
        <button
          class="provider-row"
          class:is-active={entry.id === settings.selected}
          type="button"
          data-provider-id={entry.id}
          aria-current={entry.id === settings.selected ? "true" : undefined}
          onclick={() => settings.select(entry.id)}
          onkeydown={(event) => onProviderKeydown(event, entry.id)}
        >
          <ProviderGlyph id={entry.id} baseUrl={entry.provider.baseUrl} title={entry.provider.name} size={22} />
          <span class="provider-copy">
            <span class="provider-name">{entry.provider.name || formatModelName(entry.id)}</span>
            <span class="provider-meta">{modelCountLabel(Object.keys(entry.provider.models).length)}</span>
          </span>
          {#if entry.active}
            <span class="provider-active" aria-label={t("Active provider")}>
              <Icon name="check" size={13} />
            </span>
          {/if}
        </button>
      {/each}
      {#if settings.filteredProviders.length === 0}
        <div class="st-empty">
          {settings.providerSearch.trim() ? t("No results found.") : t("No providers.")}
        </div>
      {/if}
    {/if}
  </div>
{:else}
  <label class="st-search provider-search">
    <Icon name="search" size={14} />
    <input
      bind:value={settings.searchProviderQuery}
      placeholder={t("Search web providers")}
      aria-label={t("Search web providers")}
      onkeydown={(event) => {
        if (event.key === "Escape" && settings.searchProviderQuery.length > 0) {
          event.preventDefault();
          event.stopPropagation();
          settings.searchProviderQuery = "";
        }
      }}
    />
    {#if settings.searchProviderQuery.length > 0}
      <button
        class="st-search-clear"
        type="button"
        aria-label={t("Clear search")}
        onclick={() => (settings.searchProviderQuery = "")}
      >
        <Icon name="x" size={12} />
      </button>
    {/if}
  </label>

  <div class="provider-list">
    {#if aiSearchProviders.length > 0}
      <div class="ws-rail-group">{t("AI search")}</div>
      {#each aiSearchProviders as meta (meta.id)}
        <button
          class="provider-row"
          class:is-active={meta.id === settings.selectedSearchProvider}
          type="button"
          data-search-id={meta.id}
          aria-current={meta.id === settings.selectedSearchProvider ? "true" : undefined}
          onclick={() => (settings.selectedSearchProvider = meta.id)}
          onkeydown={(event) => onSearchKeydown(event, meta.id)}
        >
          <WebSearchGlyph id={meta.id} size={22} />
          <span class="provider-copy">
            <span class="provider-name">{meta.name}</span>
            <span class="provider-meta">{searchMetaLabel(meta.id)}</span>
          </span>
          {#if meta.id === activeSearchId}
            <span class="provider-active" aria-label={t("Active search provider")}>
              <Icon name="check" size={13} />
            </span>
          {/if}
        </button>
      {/each}
    {/if}

    {#if webSearchProviders.length > 0}
      <div class="ws-rail-group">{t("Classic web search")}</div>
      {#each webSearchProviders as meta (meta.id)}
        <button
          class="provider-row"
          class:is-active={meta.id === settings.selectedSearchProvider}
          type="button"
          data-search-id={meta.id}
          aria-current={meta.id === settings.selectedSearchProvider ? "true" : undefined}
          onclick={() => (settings.selectedSearchProvider = meta.id)}
          onkeydown={(event) => onSearchKeydown(event, meta.id)}
        >
          <WebSearchGlyph id={meta.id} size={22} />
          <span class="provider-copy">
            <span class="provider-name">{meta.name}</span>
            <span class="provider-meta">{searchMetaLabel(meta.id)}</span>
          </span>
          {#if meta.id === activeSearchId}
            <span class="provider-active" aria-label={t("Active search provider")}>
              <Icon name="check" size={13} />
            </span>
          {/if}
        </button>
      {/each}
    {/if}

    {#if aiSearchProviders.length === 0 && webSearchProviders.length === 0}
      <div class="st-empty">{t("No results found.")}</div>
    {/if}
  </div>
{/if}
