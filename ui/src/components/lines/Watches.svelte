<script lang="ts">
  import type { LinesLineState, LinesWatch } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { date,results,schedule } from "../../lib/lines/labels";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import WatchEditor from "./WatchEditor.svelte";
  let {item}:{item:LinesLineState}=$props();
  const lines=useLines();
  let editing=$state<LinesWatch|null>();
</script>
<section>
  <div class="ln-row ln-between">
    <h2 class="ln-title">{t("Watches")}</h2>
    <button class="st-btn st-btn--primary" onclick={()=>editing=null}><Icon name="plus" size={16}/>{t("New watch")}</button>
  </div>
  {#each item.watches as watch (watch.id)}
    <div class="ln-item ln-row">
      <button class="ln-copy" onclick={()=>editing=watch}>
        <span class="ln-label">{watch.title}</span>
        <span>{schedule(watch.when)}</span>
        {#if watch.lastRunAt}
          <span class="ln-meta">{date(watch.lastRunAt)} · {watch.lastResult?t(results[watch.lastResult]):""}</span>
        {/if}
      </button>
      <label class="st-switch">
        <input type="checkbox" aria-label={watch.title} checked={watch.enabled}
          onchange={e=>lines.send({type:"lines.watches.save",lineId:item.line.id,watch:{...watch,enabled:e.currentTarget.checked}})}/>
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      <button class="st-btn st-btn--quiet" onclick={()=>lines.send({type:"lines.watches.run",lineId:item.line.id,id:watch.id})}>{t("Run now")}</button>
    </div>
  {/each}
</section>
{#if editing!==undefined}
  <WatchEditor watch={editing} lineId={item.line.id} close={()=>editing=undefined}/>
{/if}
<style>
  .ln-item {gap:16px}
  .ln-copy {flex-basis:210px;font-size:13px;color:var(--text-2)}
  .ln-copy:hover .ln-label {color:var(--primary)}
</style>
