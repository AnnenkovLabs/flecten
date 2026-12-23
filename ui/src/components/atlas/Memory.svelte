<script lang="ts">
  import { onMount } from "svelte";
  import { api, type MemoryRecord } from "../../lib/atlas/api";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Empty from "./Empty.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  let records = $state.raw<MemoryRecord[]>();
  let confirm = $state("");
  const topics = $derived([...new Set((records ?? []).map(r => r.topic))]);
  async function load() {
    try { records = (await api("memory.list", {})).records; }
    catch (error) { atlas.fail(error); }
  }
  const forget = (id: string) => api("memory.forget", {id}).then(load).catch(atlas.fail);
  onMount(() => { void load(); });
</script>

<div class="at-scroll">
  <div class="at-column">
    <h1 class="at-title">{t("Memory")}</h1>
    {#if records?.length}
      <p class="at-text">{t("What agents remember about this project")}</p>
      {#each topics as topic}
        <h2 class="at-heading">{topic || t("Other")}</h2>
        <ul class="at-card at-list">
          {#each records.filter(r => r.topic === topic) as record (record.id)}
            <li>
              <span class="text">{record.text}</span>
              {#if confirm === record.id}
                <span class="at-row">
                  <button type="button" class="st-btn" onclick={() => confirm = ""}>{t("Cancel")}</button>
                  <button type="button" class="st-btn st-btn--danger" onclick={() => forget(record.id)}>{t("Forget")}</button>
                </span>
              {:else}
                <button type="button" class="at-quiet forget" onclick={() => confirm = record.id}>{t("Forget")}</button>
              {/if}
            </li>
          {/each}
        </ul>
      {/each}
    {:else if records}
      <Empty icon="brain" text={t("Nothing yet. Agents save decisions and preferences here as they work.")}/>
    {/if}
  </div>
</div>

<style>
  li { font-size: 14px; }
  .text { flex: 1 1 260px; min-width: 0; line-height: 1.55; white-space: pre-wrap; overflow-wrap: anywhere; color: var(--text); }
  li:not(:hover, :focus-within) .forget { opacity: 0; }
  @media (pointer: coarse) { li:not(:hover, :focus-within) .forget { opacity: 1; } }
</style>
