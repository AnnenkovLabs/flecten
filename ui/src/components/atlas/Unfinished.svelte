<script lang="ts">
  import {onMount} from "svelte";
  import type { AtlasUnfinished } from "../../../../shared/atlas";
  import { api } from "../../lib/atlas/api";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { stateLabel } from "../../lib/atlas/labels";
  import { relativeTime } from "../../lib/ui-polish";
  import { t } from "../../lib/i18n.svelte";

  let {atlas}:{atlas:AtlasStore} = $props();
  let items = $state.raw<AtlasUnfinished[]>();
  async function load() {
    try { items=(await api("atlas.unfinished",{})).items; }
    catch(error){ atlas.fail(error); }
  }
  onMount(()=>{void load();});
</script>

<div class="at-scroll at-padded">
  <h1 class="at-title">{t("Unfinished")}</h1>
  {#if items}
    {#each items as item}
      <article>
        <div class="summary">
          <div class="at-row"><strong>{item.title}</strong><span class="at-pill">{stateLabel(item.state)}</span></div>
          <p>{item.where}</p>
          <span class="at-meta">{relativeTime(item.updatedAt)}</span>
        </div>
        <div class="at-row">
          <button class="st-btn" disabled={item.state==="running" || item.state==="waiting"} onclick={()=>atlas.chat.open(item.sessionId,true)}>{t("Resume")}</button>
          <button class="st-btn" onclick={()=>atlas.chat.open(item.sessionId)}>{t("Open")}</button>
          {#if item.state==="unapplied" && item.sandboxId}
            <button class="st-btn" onclick={()=>item.sandboxId && api("sandboxes.apply",{id:item.sandboxId}).then(load).catch(atlas.fail)}>{t("Apply changes")}</button>
          {/if}
        </div>
      </article>
    {:else}<p>{t("Nothing left unfinished.")}</p>{/each}
  {/if}
</div>
<style>
  article {display:flex;flex-wrap:wrap;align-items:center;gap:12px;padding:20px 0;border-top:1px solid var(--line)}
  .summary {flex:1 1 320px;overflow-wrap:anywhere}
  strong {font-size:16px;font-weight:600;color:var(--text)}
  p {line-height:1.6;color:var(--text-2);margin:6px 0}
</style>
