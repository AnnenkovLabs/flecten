<script lang="ts">
  import {
    WEB_SEARCH_PROVIDERS,
    type WebSearchCategory,
    type WebSearchProviderId,
    webSearchProviderMeta,
  } from "../../../../shared/web-search";
  import { tick } from "svelte";
  import { moveInList } from "../../lib/settings/navigation";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { ensureWebSearchConfig, webSearchStatusLabel } from "../../lib/settings/web-search";
  import type { HarnessSettings } from "../../lib/types";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import SettingsRow from "./SettingsRow.svelte";
  import WebSearchGlyph from "./WebSearchGlyph.svelte";

  interface Props {
    config: HarnessSettings;
    onConfigure?: ((id: WebSearchProviderId) => void) | undefined;
  }

  const uid = $props.id();
  const menuId = `${uid}-listbox`;

  let { config, onConfigure }: Props = $props();
  let open = $state(false);
  let list = $state<HTMLDivElement>();
  let trigger = $state<HTMLButtonElement | null>(null);

  const activeId = $derived<WebSearchProviderId>(config.webSearch?.provider ?? "duckduckgo");
  const activeMeta = $derived(webSearchProviderMeta(activeId));
  const activeStatus = $derived(webSearchStatusLabel(activeId, config, settings.info, settings.clearApiKeys));
  const groups: Array<{ category: WebSearchCategory; title: string }> = $derived([
    { category: "ai", title: t("AI search") },
    { category: "web", title: t("Classic web search") },
  ]);

  async function show(edge?: string): Promise<void> {
    open = true;
    await tick();
    if (!open || !list) return;
    const options = list.querySelectorAll<HTMLButtonElement>('[role="option"]');
    const current = list.querySelector<HTMLButtonElement>('[aria-selected="true"]');
    const target = edge === "Home" ? options[0] : edge === "End" ? options[options.length - 1] : current;
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: "nearest" });
  }

  function close(): void {
    open = false;
    trigger?.focus({ preventScroll: true });
  }

  function navigate(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); }
      close();
    } else moveInList(event, list ?? null, '[role="option"]');
  }

  function selectProvider(id: WebSearchProviderId): void {
    if (id !== activeId) ensureWebSearchConfig(config).provider = id;
    close();
  }
</script>

<div class="st-group">
  <h3 class="st-group-title">{t("Web search")}</h3>
  <div class="st-card">
    <SettingsRow
      title={t("Active search provider")}
      description={t("Used by web_search across chats. Freshness, region, and domain filters are chosen automatically by the agent.")}
      stacked
    >
      <div class="ws-default-row">
        <button
          bind:this={trigger}
          type="button"
          role="combobox"
          class="ws-picker-btn"
          class:is-open={open}
          aria-label={t("Active search provider")}
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-controls={open ? menuId : undefined}
          onclick={() => open ? close() : void show()}
          onkeydown={(event) => {
            if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
            event.preventDefault();
            void show(event.key);
          }}
        >
          <span class="ws-picker-copy">
            <WebSearchGlyph id={activeMeta.id} size={18} />
            <span class="ws-picker-name">{activeMeta.name}</span>
            <span class="ws-picker-status">{activeStatus}</span>
          </span>
          <Icon name="chevron-down" size={14} class="ws-picker-chevron" />
        </button>

        {#if onConfigure}
          <button
            class="st-btn st-btn--quiet ws-configure-btn"
            type="button"
            onclick={() => onConfigure(activeId)}
          >
            {t("Configure")}
          </button>
        {/if}
      </div>
    </SettingsRow>
  </div>
</div>

{#if open && trigger}
  <FloatingMenu
    anchor={trigger}
    label={t("Active search provider")}
    width={340}
    maxHeight={380}
    preferred="below"
    onClose={() => (open = false)}
  >
    <div id={menuId} bind:this={list} class="ws-picker-menu" role="listbox" aria-label={t("Active search provider")}>
      {#each groups as group (group.category)}
        <div class="ws-picker-group">{group.title}</div>
        {#each WEB_SEARCH_PROVIDERS.filter((item) => item.category === group.category) as item (item.id)}
          {@const selected = item.id === activeId}
          <button
            type="button"
            role="option"
            tabindex="-1"
            onkeydown={navigate}
            class="ws-picker-option"
            class:is-selected={selected}
            aria-selected={selected}
            onclick={() => selectProvider(item.id)}
          >
            <WebSearchGlyph id={item.id} size={18} />
            <span class="ws-picker-option-name">{item.name}</span>
            <span class="ws-picker-option-meta">
              {webSearchStatusLabel(item.id, config, settings.info, settings.clearApiKeys)}
            </span>
            {#if selected}
              <Icon name="check" size={14} class="ws-picker-check" />
            {/if}
          </button>
        {/each}
      {/each}
    </div>
  </FloatingMenu>
{/if}

<style>
  .ws-default-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-width: 0;
    margin-top: 2px;
  }

  .ws-picker-btn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex: 1 1 240px;
    min-width: 0;
    max-width: 380px;
    height: var(--control-h);
    padding: 0 11px;
    border-radius: calc(8px * var(--round));
    background: var(--bg);
    color: var(--text);
    font-size: 13px;
    box-shadow: inset 0 0 0 1px var(--line-strong);
    transition: background var(--t-touch) var(--ease);
  }

  .ws-picker-btn:hover,
  .ws-picker-btn.is-open {
    background: var(--raised);
  }

  .ws-picker-copy {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .ws-picker-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }

  .ws-picker-status {
    flex: none;
    color: var(--muted);
    font-size: 12px;
  }

  .ws-picker-btn :global(.ws-picker-chevron) {
    flex: none;
    transition: rotate var(--t-touch) var(--ease);
    color: var(--muted);
  }

  .ws-picker-btn.is-open :global(.ws-picker-chevron) { rotate: 180deg; }

  .ws-configure-btn {
    height: var(--control-h);
    border-radius: calc(8px * var(--round));
    box-shadow: inset 0 0 0 1px var(--line);
  }

  .ws-picker-menu {
    display: grid;
    gap: 2px;
    padding: 6px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .ws-picker-group {
    padding: 6px 8px 3px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .ws-picker-option {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: var(--control-h);
    padding: 6px 8px;
    transition: background-color var(--t-touch) var(--ease);
    border-radius: calc(7px * var(--round));
    color: var(--text);
    font-size: 13px;
    text-align: left;
  }

  .ws-picker-option:focus-visible { outline-offset: -2px; }

  .ws-picker-option:hover,
  .ws-picker-option.is-selected {
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }

  .ws-picker-option-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-picker-option-meta {
    flex: none;
    color: var(--muted);
    font-size: 12px;
  }

  .ws-picker-option :global(.ws-picker-check) {
    flex: none;
    color: var(--primary);
  }
</style>
