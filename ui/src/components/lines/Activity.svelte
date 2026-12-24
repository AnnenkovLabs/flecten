<script lang="ts">
  import { untrack } from "svelte";
  import type { LinesJournalEntry, LinesLineState } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { date,money,time } from "../../lib/lines/labels";
  import { type LinesAct,story } from "../../lib/lines/story";
  import { i18n,t } from "../../lib/i18n.svelte";
  import type { IconName } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import Sheet from "./Sheet.svelte";

  let {item}:{item:LinesLineState}=$props();
  const lines=useLines();
  const kindIcons={message:"chat",task:"tasks",incident:"bell",watch:"eye",thread:"lines",digest:"layers",stale:"hourglass",reconcile:"refresh",first_run:"spark",plugin:"server",github:"branch",snooze:"clock",action:"edit"} as const;
  const actIcons:Record<LinesAct,IconName>={
    "thread.created":"lines","thread.updated":"lines","thread.done":"check","thread.cancelled":"x","thread.handed":"arrow-up-right",
    "watch.created":"eye","watch.updated":"eye","watch.deleted":"eye-off","watch.paused":"eye-off","watch.resumed":"eye","watch.expired":"eye-off",
    "task.approved":"key","task.finished":"tasks","task.failed":"tasks","task.interrupted":"tasks","task.asked":"tasks",
    "sandbox.applied":"file","desktop.asked":"flamewake",
    "person.allowed":"check","person.denied":"x","person.answered":"chat","person.done":"check","person.cancelled":"x",
    undone:"undo",
  };
  const target=untrack(()=>lines.journalEntry);
  const journal=$derived(target && !item.journal.some(e=>e.id===target.id)?[...item.journal,target]:item.journal);
  /** Said elsewhere: their own messages, and an undo, which the undone row already tells. */
  const hidden=(e:LinesJournalEntry)=>e.id!==target?.id && (e.act==="undone" || (e.kind==="message" && e.decision!=="failed"));
  const quiet=(e:LinesJournalEntry)=>e.act
    ?e.act==="thread.updated" || e.act==="watch.updated"
    :e.kind!=="action" && (e.decision==="silent" || e.decision==="skipped");
  const days=$derived.by(()=>{
    const groups=new Map<string,{at:string;cost:number;rows:LinesJournalEntry[];quiet:LinesJournalEntry[]}>();
    for(const entry of journal.toSorted((a,b)=>Date.parse(b.at)-Date.parse(a.at))){
      const key=new Date(entry.at).toDateString();
      const group=groups.get(key)??{at:entry.at,cost:0,rows:[],quiet:[]};
      groups.set(key,group);
      group.cost+=entry.costUsd??0;
      if(!hidden(entry)) (quiet(entry)?group.quiet:group.rows).push(entry);
    }
    return [...groups].filter(([,g])=>g.rows.length || g.quiet.length);
  });
  function dayName(at:string){
    const day=new Date(at).toDateString();
    const near=new Date();
    if(day===near.toDateString()) return t("Today");
    near.setDate(near.getDate()-1);
    if(day===near.toDateString()) return t("Yesterday");
    return new Date(at).toLocaleDateString(i18n.locale,{dateStyle:"long"});
  }
  const today=(at:string)=>new Date(at).toDateString()===new Date().toDateString();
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
{#snippet row(entry:LinesJournalEntry)}
  {@const said=story(entry)}
  {@const call=entry.decision==="spoke"?entry.toolCallId:undefined}
  <div class="entry" class:failed={entry.decision==="failed" || entry.act==="task.failed"} use:reveal={entry.id}>
    <span class="slot"><Icon name={entry.act?actIcons[entry.act]:kindIcons[entry.kind]} size={16}/></span>
    <div class="ln-copy">
      <span class="ln-label">{said.title}</span>
      <span class="what">{said.what}</span>
      {#if said.note}
        {#if (entry.act==="task.approved" || entry.act==="person.allowed" || entry.act==="person.denied") && entry.source!=="desktop"}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex (the tooltip with the full command opens on focus) -->
          <code tabindex="0" data-tooltip={said.note}>{said.note}</code>
        {:else}<span class="note">{said.note}</span>{/if}
      {/if}
      {#if entry.undone || entry.undo || call}
        <div class="ln-row links">
          {#if entry.undone}<span class="ln-meta">{t("Undone")}</span>
          {:else if entry.undo}<button class="ln-link" onclick={()=>lines.send({type:"lines.undo",lineId:item.line.id,entryId:entry.id})}>{t("Undo")}</button>{/if}
          {#if call}<button class="ln-link" onclick={()=>jump(call,item.sessionId)}>{t("Show message")}</button>{/if}
        </div>
      {/if}
    </div>
    <time class="ln-meta" datetime={entry.at}>{time(entry.at)}</time>
  </div>
{/snippet}
<Sheet title={t("Line activity")} {close}>
  {#if item.digest.length}
    <section class="ln-card untold">
      <h3 class="ln-label">{t("Not told yet")}</h3>
      {#if item.line.initiative}
        <p>{t("{0} will tell you when you are back.",[item.line.name])}</p>
      {:else}
        <p>{t("{0} may not write first, so this waits for the digest.",[item.line.name])}</p>
        <button class="st-btn" onclick={()=>lines.send({type:"lines.line.update",id:item.line.id,patch:{initiative:true}})}>{t("Let it write first")}</button>
      {/if}
      {#each item.digest as held}
        <div class="held">
          <span>{held.act==="watch.expired"?`${held.source} · ${t("Paused after 14 days without news")}`:held.text}</span>
          <time class="ln-meta" datetime={held.at}>{today(held.at)?time(held.at):date(held.at)}</time>
        </div>
      {/each}
    </section>
  {/if}
  {#each days as [key,group] (key)}
    <section>
      <header class="ln-row ln-between">
        <h3 class="ln-meta">{dayName(group.at)}</h3>
        {#if group.cost>=0.005}<span class="ln-meta">{money(group.cost)}</span>{/if}
      </header>
      {#each group.rows as entry (entry.id)}{@render row(entry)}{/each}
      {#if group.quiet.length}
        <details open={group.quiet.some(e=>e.id===target?.id)}>
          <summary>{t("Nothing new: {0}",[group.quiet.length])}</summary>
          {#each group.quiet as entry (entry.id)}{@render row(entry)}{/each}
        </details>
      {/if}
    </section>
  {:else}
    {#if !item.digest.length}<p class="ln-meta">{t("Nothing here yet. Whatever {0} does on its own will show up here.",[item.line.name])}</p>{/if}
  {/each}
</Sheet>
<style>
  h3,p {margin:0}
  header {font-variant-numeric:tabular-nums}
  header h3 {font-weight:600;color:var(--text-2)}
  .untold {display:grid;gap:10px;justify-items:start}
  .held {display:grid;grid-template-columns:minmax(0,1fr) auto;gap:12px;justify-self:stretch;align-items:baseline;padding-top:10px;border-top:1px solid var(--line);white-space:pre-wrap;font-variant-numeric:tabular-nums}
  .entry {display:grid;grid-template-columns:20px minmax(0,1fr) auto;gap:10px;align-items:start;padding:12px 0;border-bottom:1px solid var(--line)}
  .slot {display:grid;place-items:center;height:20px;color:var(--muted)}
  .entry .ln-copy {gap:2px;line-height:1.45}
  .what {font-size:13px;color:var(--text-2)}
  .note {font-size:13px}
  code {display:block;margin-top:2px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-family:var(--mono);font-size:12px;color:var(--text)}
  .failed .slot,.failed .what {color:var(--warning)}
  .links {gap:14px}
  .links button {min-height:28px}
  time {line-height:20px;font-variant-numeric:tabular-nums}
</style>
