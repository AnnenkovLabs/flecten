<script lang="ts">
  import type { AtlasBoard, AtlasEntry } from "../../../../shared/atlas";
  import { api } from "../../lib/atlas/api";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { statusLabel } from "../../lib/atlas/labels";
  import Icon from "../Icon.svelte";

  let {atlas}:{atlas:AtlasStore} = $props();
  let boards = $state.raw<AtlasBoard[]>([]);
  const scheduled = $derived(atlas.milestones.filter(m=>m.due).sort((a,b)=>String(a.due).localeCompare(String(b.due))));
  const months = $derived([...new Set(scheduled.map(m=>m.due?.slice(0,7)))]);
  const unscheduled = $derived(atlas.milestones.filter(m=>!m.due));
  $effect(()=>{
    const space = atlas.space;
    let active = true;
    void Promise.all(atlas.boards.map(({path})=>api("atlas.board.get",{space,path})))
      .then(result=>{if(active)boards=result;}).catch(atlas.fail);
    return ()=>{active=false;};
  });
  // A hand-written due date that is not ISO stays as it is.
  function date(due:string) {
    const day=new Date(due+"T00:00:00");
    return Number.isNaN(day.getTime())?due:day.toLocaleDateString(i18n.locale,{day:"numeric",month:"long",year:"numeric"});
  }
  function progress(m:AtlasEntry) {
    let total=0, done=0;
    for (const board of boards) for (const card of board.cards) {
      if (card.milestone !== m.title) continue;
      total++;
      if (board.columns.find(c=>c.id===card.status)?.role==="done") done++;
    }
    return {total,done};
  }
</script>
{#snippet milestone(m:AtlasEntry)}
  {@const count=progress(m)}
  <button class="milestone" onclick={()=>atlas.open(m)}>
    <strong>{m.title}</strong>
    <div class="at-meta">{m.due?date(m.due):""}{m.due && m.status?" · ":""}{m.status?statusLabel(m.status):""}</div>
    <div class="progress"><progress max={count.total||1} value={count.done} aria-label={t("Done")}></progress>{count.done} / {count.total}</div>
  </button>
{/snippet}

<div class="at-scroll at-padded">
  <div class="at-row"><h1 class="at-title">{t("Roadmap")}</h1>
    <button class="st-btn st-btn--primary" onclick={()=>atlas.createKind="milestone"}><Icon name="plus" size={15}/>{t("New milestone")}</button>
  </div>
  <div class="timeline">
    {#each months as month}
      <section>
        <h2 class="at-label">{new Date(month+"-01T00:00:00").toLocaleDateString(i18n.locale,{month:"long",year:"numeric"})}</h2>
        {#each scheduled.filter(m=>m.due?.slice(0,7)===month) as m}{@render milestone(m)}{/each}
      </section>
    {/each}
  </div>
  {#if unscheduled.length}
    <h2 class="at-label">{t("Not scheduled")}</h2>
    <div class="at-row">{#each unscheduled as m}{@render milestone(m)}{/each}</div>
  {/if}
</div>
<style>
  .at-row {justify-content:space-between}
  .at-row h1 {margin:0}
  .timeline {display:flex;overflow:auto;margin-block:32px}
  section {flex:1 0 230px;padding-right:16px}
  section h2 {border-bottom:2px solid var(--primary);padding:0 0 12px}
  .milestone {display:grid;gap:6px;text-align:start;width:100%;padding:16px 0;margin-bottom:8px;overflow-wrap:anywhere}
  strong {font-weight:600;color:var(--text);font-size:16px}
  .milestone:hover strong {color:var(--primary)}
  .progress {display:flex;align-items:center;gap:12px;color:var(--text-2);font-size:12px}
  progress {flex:1;min-width:0;height:6px;accent-color:var(--primary)}
  progress::-webkit-progress-bar {border-radius:5px;background:var(--raised-hover)}
  progress::-webkit-progress-value {border-radius:5px;background:var(--primary)}
  @media(width < 720px){.timeline{display:block}section{padding:0}}
</style>
