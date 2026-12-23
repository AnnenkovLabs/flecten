<script lang="ts">
  import { onMount } from "svelte";
  import type { AgentCard, ModuleCardItem } from "../../../../shared/agent-cards";
  import { moduleCards } from "../../lib/agent-cards/modules.svelte";
  import { moduleState } from "../../lib/agent-cards/state";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import Spinner from "../git/Spinner.svelte";
  import Icon from "../Icon.svelte";
  import "./cards.css";

  let { card }: { card: Extract<AgentCard, { kind: "module_cards" }> } = $props();
  const store = moduleCards.store;
  const primary = $derived(card.modules.length === 1);

  onMount(() => {
    const refresh = () => void moduleCards.refresh();
    refresh();
    window.addEventListener("flecten.modules.changed", refresh);
    return () => window.removeEventListener("flecten.modules.changed", refresh);
  });

  function view(item: ModuleCardItem) {
    const installed = store.snapshot.modules.find((module) => module.name === item.name);
    const listed = moduleCards.entry(item) !== undefined;
    // A catalog that failed to load leaves nothing to install from; its reason is the row's.
    const error = moduleCards.errors[item.name] ?? (listed ? "" : store.error);
    const state = moduleState({
      installed: installed !== undefined,
      installing: moduleCards.installing === item.name,
      error: error || undefined,
      listed,
      loading: store.loading,
    });
    return { state, error, enabled: installed?.enabled === true };
  }
</script>

<section class="agent-card feedback-surface" data-feedback="neutral" aria-label={t("Modules")}>
  {#if card.reason}<p class="agent-lead">{card.reason}</p>{/if}
  <ul>
    {#each card.modules as item (item.name)}
      {@const row = view(item)}
      <li class="agent-row">
        <span class="agent-icon" aria-hidden="true">
          <Icon name={item.category === "workflow" ? "tasks" : item.category === "interface" ? "panel-left" : "layers"} size={18} />
        </span>
        <div class="agent-text">
          <p class="agent-title">{item.title}</p>
          {#if row.state === "failed"}
            <p class="agent-meta is-error is-clamped" role="alert" data-tooltip={row.error}>{row.error}</p>
          {:else if row.state === "installed" && !row.enabled}
            <p class="agent-meta" role="status">{t("Installed. Turn it on in Settings.")}</p>
          {:else if row.state === "unlisted"}
            <p class="agent-meta">{t("Not in a connected catalog")}</p>
          {:else}
            <p class="agent-meta is-clamped">{item.description}</p>
          {/if}
          {#if row.state === "install" && settings.dirty}
            <p class="agent-meta">{t("Save or discard settings changes before managing modules.")}</p>
          {/if}
        </div>
        <div class="agent-actions">
          {#if row.state === "installed"}
            <button class="st-btn" type="button" onclick={() => void settings.openPanel("modules")}>{t("Open")}</button>
          {:else if row.state === "installing"}
            <button class="st-btn" type="button" disabled aria-busy="true"><Spinner />{t("Installing…")}</button>
          {:else if row.state === "failed"}
            <button class="st-btn" type="button" disabled={store.locked} onclick={() => void (moduleCards.errors[item.name] ? moduleCards.install(item) : store.marketplace({ action: "list", refresh: true }))}>{t("Retry")}</button>
          {:else if row.state === "install" || row.state === "loading"}
            <button class="st-btn" class:st-btn--primary={primary} type="button" disabled={row.state === "loading" || store.locked || moduleCards.installing !== ""} onclick={() => void moduleCards.install(item)}>{t("Install")}</button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
</section>
