<script lang="ts">
  import {onMount} from "svelte";
  import {api,type MemoryRecord} from "../../lib/atlas/api";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { kindLabel } from "../../lib/atlas/labels";
  import DictionarySettings from "../settings/DictionarySettings.svelte";

  let {atlas}:{atlas:AtlasStore} = $props();
  let tab=$state(0);
  let records=$state.raw<MemoryRecord[]>([]);
  let confirm=$state("");
  const topics=$derived([...new Set(records.map(r=>r.topic))]);
  async function load(){
    try { records=(await api("memory.list",{})).records; }
    catch(error){atlas.fail(error);}
  }
  onMount(()=>{void load();});
</script>
<div class="at-row tabs">
  {#each [t("Project memory"),t("Twin"),t("Dictionary")] as title,i}
    <button aria-pressed={tab===i} onclick={()=>tab=i}>{title}</button>
  {/each}
</div>
{#if tab===1}
  {#await import("../twin/TwinPanel.svelte") then module}
    <module.default run={atlas.run} twin={atlas.run.twin} onClose={()=>tab=0} />
  {/await}
{:else}
  <div class="at-scroll at-padded">
    {#if tab===2}
      <DictionarySettings dictionary={atlas.run.dictionary} />
    {:else}
      <h1 class="at-title">{t("Memory")}</h1>
      {#each topics as topic}
        <section>
          <h2>{topic || t("Other")}</h2>
          {#each records.filter(r=>r.topic===topic) as record}
            <article>
              <div class="at-row">
                <span class="at-pill">{kindLabel(record.kind)}</span>
                {#if confirm===record.id}
                  <button class="st-btn" onclick={()=>confirm=""}>{t("Cancel")}</button>
                  <button class="st-btn st-btn--danger" onclick={()=>api("memory.forget",{id:record.id}).then(load).catch(atlas.fail)}>{t("Forget")}</button>
                {:else}<button class="st-btn st-btn--quiet" onclick={()=>confirm=record.id}>{t("Forget")}</button>{/if}
              </div>
              <p>{record.text}</p>
              {#each record.sources as source}
                {#if source.quote && source.role!=="legacy"}<blockquote>{source.quote}</blockquote>{/if}
              {/each}
            </article>
          {/each}
        </section>
      {/each}
    {/if}
  </div>
{/if}
<style>
  .tabs {padding:12px 16px;border-bottom:1px solid var(--line)}
  .tabs button {font-size:13px;border-radius:8px;padding:8px;color:var(--text-2)}
  .tabs [aria-pressed=true] {background:var(--raised-hover);color:var(--primary)}
  section {margin-bottom:28px;overflow-wrap:anywhere}
  h2 {font-size:18px;font-weight:600;margin:0 0 8px;color:var(--text)}
  article {border-top:1px solid var(--line);padding:12px 0}
  span {margin-right:auto}
  p,blockquote {white-space:pre-wrap;line-height:1.65;margin:8px 0;font-size:15px}
  blockquote {border-left:2px solid var(--line-strong);padding-left:14px;color:var(--text-2);font-size:14px}
</style>
