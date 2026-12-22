<script lang="ts">
  import { untrack } from "svelte";
  import type { LinesLineState } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { decisions,money,time } from "../../lib/lines/labels";
  import { t } from "../../lib/i18n.svelte";
  import { countLabel } from "../../lib/format";
  import Icon from "../Icon.svelte";
  import Sheet from "./Sheet.svelte";

  let {item}:{item:LinesLineState}=$props();
  const lines=useLines();
  const chips={all:"All",spoke:"Spoke",held:"Held",skipped:"Skipped",action:"Actions"} as const;
  const icons={message:"chat",task:"tasks",incident:"bell",watch:"eye",thread:"lines",digest:"layers",stale:"hourglass",reconcile:"refresh",first_run:"spark",plugin:"server",github:"branch",snooze:"clock",action:"undo"} as const;
  let filter=$state<keyof typeof chips>("all");
  const today=$derived(item.journal.filter(e=>new Date(e.at).toDateString()===new Date().toDateString()));
  const checks=$derived(today.filter(e=>e.kind!=="message").length);
  const sent=$derived(today.filter(e=>e.decision==="spoke").length);
  const held=$derived(today.filter(e=>e.decision==="held").length);
  const target=untrack(()=>lines.journalEntry);
  const journal=$derived(target && !item.journal.some(e=>e.id===target.id)?[...item.journal,target]:item.journal);
  const entries=$derived(journal.filter(e=>filter==="all" || filter===e.decision || (filter==="action" && e.kind==="action")));
  function reveal(node:HTMLElement,id:string){
    if(target?.id===id){requestAnimationFrame(()=>node.scrollIntoView({block:"center"}));lines.journalEntry=undefined;}
  }
  function close(){lines.panel=null;lines.journalEntry=undefined}
  function jump(id:string,sessionId:string){
    lines.jump=id;
    if(sessionId!==lines.current?.sessionId) void lines.open(sessionId);
    close();lines.sheet=null;
  }
</script>
<Sheet title={t("Line activity")} {close}>
  <div class="summary">
    {t("Today: {0}, {1}, {2} held until you're back",[countLabel(checks,"check"),countLabel(sent,"message"),held])}
  </div>
  <div class="ln-row">
    {#each Object.entries(chips) as [id,label]}
      <button class="st-chip" class:is-on={filter===id} aria-pressed={filter===id} onclick={()=>filter=id as keyof typeof chips}>{t(label)}</button>
    {/each}
  </div>
  <div>
    {#each entries as entry (entry.id)}
      {@const call=entry.toolCallId}
      <div class="entry ln-item" use:reveal={entry.id}>
        <time class="ln-meta" datetime={entry.at}>{time(entry.at)}</time>
        <Icon name={icons[entry.kind]} size={16}/>
        <div class="ln-copy">
          <div class="ln-row">
            <span class="ln-label">{entry.source}</span>
            {#if entry.kind==="action"}
              {#if entry.undone}<span class="ln-meta">{t("Undone")}</span>
              {:else if entry.undo}<button class="ln-link" onclick={()=>lines.send({type:"lines.undo",lineId:item.line.id,entryId:entry.id})}>{t("Undo")}</button>{/if}
            {:else if call && entry.decision==="spoke"}
              <button class="ln-pill active" onclick={()=>jump(call,item.sessionId)}>{t("Spoke")} <Icon name="arrow-up-right" size={13}/></button>
            {:else}
              <span class="ln-pill" class:warn={entry.decision==="failed"}>{t(decisions[entry.decision])}</span>
            {/if}
          </div>
          <span class="ln-meta">{entry.reason}</span>
        </div>
        {#if entry.costUsd!==undefined}<span class="ln-meta">{money(entry.costUsd)}</span>{/if}
      </div>
    {/each}
  </div>
  {#if item.digest.length}
    <h2 class="ln-title">{t("Held until you're back")}</h2>
    {#each item.digest as entry}
      <div class="ln-copy"><span class="ln-meta">{time(entry.at)} · {entry.source}</span>{entry.text}</div>
    {/each}
  {/if}
</Sheet>
<style>
  .summary {font-size:14px;color:var(--text)}
  .entry {display:flex;align-items:baseline;gap:14px;font-variant-numeric:tabular-nums;color:var(--muted)}
  .entry :global(svg) {align-self:flex-start;margin-top:2px}
  .entry button {gap:4px;min-height:28px}
  .entry .ln-label {font-weight:500}
  @media(width < 720px) {.entry {gap:8px}}
</style>
