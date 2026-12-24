<script lang="ts">
  import { untrack } from "svelte";
  import { LINES_GATE_FAILED,type LinesFeedback,type LinesJournalEntry,type LinesSnoozeUntil } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import { date,money } from "../../lib/lines/labels";
  import { useLines,messageOrigin } from "../../lib/lines/store.svelte";
  import { story } from "../../lib/lines/story";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";

  let {lineId,id,entry,proactive,initial}:{lineId:string;id:string;entry:LinesJournalEntry|undefined;proactive:boolean;initial:LinesFeedback|undefined}=$props();
  const lines=useLines();
  let anchor=$state<HTMLElement>();
  let menu=$state<"actions"|"why"|"remind"|"pick"|"reason">();
  let at=$state("");
  let reason=$state("");
  let value=$state(untrack(()=>initial));
  const until=$derived(lines.data?.snoozes.find(s=>s.lineId===lineId && s.toolCallId===id)?.until);
  const reminder=$derived(until?t("Reminder set for {0}",["at" in until?date(until.at):"back" in until?t("Tomorrow, when I'm back"):t("When I'm at my computer")]):t("Remind me later"));
  const other=$derived(value==="like"?"dislike":"like");
  const labels={like:"Like",dislike:"Dislike"} as const;
  export function open(element:HTMLElement){anchor=element;menu="actions"}
  function close(){menu=undefined}
  function show(element:EventTarget|null,next:typeof menu){anchor=element as HTMLElement;menu=next}
  async function react(next:LinesFeedback,note?:string){
    if(await lines.send({type:"lines.feedback",lineId,toolCallId:id,value:next,...(note?{reason:note}:{})})){
      value=next;
      menu=next==="dislike" && !note?"reason":undefined;
    }
  }
  async function set(until:LinesSnoozeUntil){
    if(await lines.send({type:"lines.snooze",lineId,toolCallId:id,until}))close();
  }
</script>

{#if value}
  <button class="tapback" aria-label={t(labels[other])} data-tooltip={t(labels[other])} onclick={e=>{anchor=e.currentTarget;void react(other)}}><Icon name={value} size={12}/></button>
{/if}
<div class="actions" class:set={!!until}>
  {#if proactive}
    {#each ["like","dislike"] as const as choice}
      <button class="st-icon-btn" aria-label={t(labels[choice])} data-tooltip={t(labels[choice])} aria-pressed={value===choice} onclick={e=>{anchor=e.currentTarget;void react(choice)}}><Icon name={choice} size={15}/></button>
    {/each}
  {/if}
  {#if entry}
    <button class="st-icon-btn" aria-label={t("Why?")} data-tooltip={t("Why?")} onclick={e=>show(e.currentTarget,"why")}><Icon name="info" size={15}/></button>
  {/if}
  <button class="st-icon-btn" aria-label={reminder} data-tooltip={reminder} aria-pressed={!!until} onclick={e=>show(e.currentTarget,"remind")}><Icon name="clock" size={15}/></button>
</div>
{#if anchor && menu}
  <FloatingMenu {anchor} label={menu==="why"?t("Why?"):menu==="actions"?t("Message"):t("Remind me later")} width={menu==="why"?344:272} maxHeight={420} onClose={close}>
    {#if menu==="why" && entry}
      {@const said=story(entry)}
      <div class="lines ln-stack detail">
        <div class="ln-copy">
          <strong class="ln-label">{said.title}</strong>
          <span class="ln-meta">{said.what}</span>
        </div>
        <span>{entry.gateReason===LINES_GATE_FAILED?t("It could not tell whether this matters, so it told you to be safe."):entry.gateReason??t("Open work was waiting for this.")}</span>
        {#if entry.excerpt}<details><summary>{t("Details")}</summary><span class="ln-meta">{entry.excerpt}</span></details>{/if}
        <div class="ln-row ln-between">
          <button class="ln-link" onclick={()=>{lines.showActivity(lineId,entry);close()}}>{t("Open in Activity")}</button>
          <span class="ln-meta">{money(entry.costUsd??0)}</span>
        </div>
      </div>
    {:else if menu==="reason"}
      <form class="lines ln-row detail" onsubmit={e=>{e.preventDefault();void react("dislike",reason.trim())}}>
        <input class="st-input" aria-label={t("Why?")} placeholder={t("Why?")} bind:value={reason}/>
        <button class="st-icon-btn" aria-label={t("Send")} disabled={!reason.trim()}><Icon name="arrow-up"/></button>
      </form>
    {:else if menu==="pick"}
      <form class="ln-stack detail" onsubmit={e=>{e.preventDefault();void set({at:new Date(at).toISOString()})}}>
        <input class="st-input" aria-label={t("Pick a time")} type="datetime-local" required bind:value={at}/>
        <button class="st-btn" disabled={!at}>{t("Save")}</button>
      </form>
    {:else if menu==="actions"}
      <div class="sidebar-action-list">
        {#if proactive}
          {#each ["like","dislike"] as const as choice}
            <button onclick={()=>react(choice)}>{t(labels[choice])}</button>
          {/each}
        {/if}
        {#if entry}<button onclick={()=>menu="why"}>{t("Why?")}</button>{/if}
        <button onclick={()=>menu="remind"}>{t("Remind me later")}</button>
      </div>
    {:else}
      <div class="sidebar-action-list">
        <button onclick={()=>set({at:new Date(Date.now()+3600000).toISOString()})}>{t("In 1 hour")}</button>
        <button onclick={()=>set({back:true})}>{t("Tomorrow, when I'm back")}</button>
        {#if messageOrigin().device!=="desktop"}<button onclick={()=>set({desk:true})}>{t("When I'm at my computer")}</button>{/if}
        <button onclick={()=>menu="pick"}>{t("Pick a time")}</button>
      </div>
    {/if}
  </FloatingMenu>
{/if}
<style>
  .detail {overflow:auto;padding:12px;overflow-wrap:anywhere}
  .detail button:not(.st-icon-btn) {text-align:start}
  .detail input {flex:1;min-width:0}
  .actions {position:absolute;inset-inline-start:calc(100% + 10px);top:50%;translate:0 -50%;display:flex;opacity:0;transition:opacity var(--t-touch) var(--ease)}
  .actions.set,:global(.wrap:hover) .actions,:global(.wrap:focus-within) .actions {opacity:1}
  .actions button[aria-pressed=true] {color:var(--primary)}
  .actions button[aria-pressed=true] :global(path) {fill:currentColor}
  /* The phone rule forces 44px buttons; a badge on the bubble corner must stay small. */
  .tapback {min-width:0 !important;min-height:0 !important;position:absolute;top:-10px;inset-inline-end:-8px;display:grid;place-items:center;width:24px;height:24px;border-radius:50%;background:var(--lines);color:var(--on-lines);box-shadow:0 0 0 2px var(--bg)}
  @media(pointer:coarse) {.actions {display:none}}
</style>
