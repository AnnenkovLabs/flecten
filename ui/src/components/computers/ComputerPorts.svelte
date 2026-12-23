<script lang="ts">
  import { onMount } from "svelte";
  import { Ports } from "../../lib/computers/ports.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Spinner from "../git/Spinner.svelte";
  import Icon from "../Icon.svelte";

  let { id }: { id: string } = $props();
  const heading = $props.id();
  const ports = new Ports(() => id);

  onMount(() => void ports.load());
</script>

<section aria-labelledby={heading}>
  <div class="head">
    <h4 class="st-label" id={heading}>{t("Open a dev server")}</h4>
    <button class="st-icon-btn" type="button" aria-label={t("Refresh")} onclick={() => ports.load()}>
      <Icon name="refresh" size={14} />
    </button>
  </div>
  {#if ports.list?.length}
    <ul>
      {#each ports.list as entry (entry.port)}
        {@const name = `${entry.program ?? t("Unknown program")} ${entry.port}`}
        <li>
          <span class="what">
            <span>{entry.program ?? t("Unknown program")} <span class="port">:{entry.port}</span></span>
            {#if entry.cwd}<span class="st-hint where" data-tooltip={entry.cwd}>{entry.cwd}</span>{/if}
          </span>
          {#if entry.local}
            <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={ports.busy === entry.port} aria-label={`${t("Close")} ${name}`} onclick={() => ports.close(entry.port)}>{t("Close")}</button>
          {/if}
          <button class="st-btn st-btn--sm" type="button" disabled={ports.busy === entry.port} aria-label={`${t("Open")} ${name}`} onclick={() => ports.open(entry.port)}>
            {#if ports.busy === entry.port}<Spinner />{/if}{t("Open")}
          </button>
        </li>
      {/each}
    </ul>
  {:else if ports.list}
    <p class="st-hint">{t("No program is listening there.")}</p>
  {:else if !ports.error}
    <p class="st-hint busy" role="status"><Spinner />{t("Loading…")}</p>
  {/if}
  {#if ports.error}<p class="st-error" role="alert">{ports.error}</p>{/if}
</section>

<style>
  section { display: grid; gap: 4px; min-width: 0; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  h4 { margin: 0; }
  ul { display: grid; gap: 4px; margin: 0; padding: 0; list-style: none; }
  li { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 12.5px; color: var(--text-body); }
  .what { display: flex; flex: 1; flex-direction: column; min-width: 0; overflow-wrap: anywhere; }
  .port { color: var(--muted); font-variant-numeric: tabular-nums; }
  .where { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .busy { display: flex; align-items: center; gap: 8px; }
</style>
