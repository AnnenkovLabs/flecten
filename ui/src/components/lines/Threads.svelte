<script lang="ts">
  import type { LinesLineState } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { closeNote } from "../../lib/lines/api";
  import { date, due, taskLabel } from "../../lib/lines/labels";
  import type { WorkRow } from "../../lib/lines/work";
  import { baseName } from "../../lib/agent";
  import { t } from "../../lib/i18n.svelte";
  import Markdown from "../Markdown.svelte";
  import Sheet from "./Sheet.svelte";

  let {item,list}:{item:LinesLineState;list:{rows:WorkRow[];finished:WorkRow[]}}=$props();
  const lines=useLines();
  const kinds={message:"Message",say:"Lines",task:"Task",watch:"Watch",atlas:"Atlas",github:"GitHub"} as const;
  let id=$state("");
  $effect(()=>{if(lines.threadId && item.threads.some(t=>t.id===lines.threadId)){id=lines.threadId;lines.threadId=""}});
  const selected=$derived(item.threads.find(thread=>thread.id===id));
  let action=$state<"done"|"cancelled">();
  let reason=$state("");
  function close(){id="";action=undefined;reason=""}
  function open({thread,task}:WorkRow){
    if(thread) id=thread.id;
    else if(task) void lines.navigate(task.project,task.sessionId);
  }
  async function submit(event:SubmitEvent) {
    event.preventDefault();
    if(action && await lines.send({type:"lines.threads.close",lineId:item.line.id,id,status:action,reason:reason.trim()||closeNote[action]})) close();
  }
</script>
{#snippet entry(row:WorkRow)}
  {@const {thread,task}=row}
  <button class="ln-item ln-row" onclick={()=>open(row)}>
    <span class="ln-copy">
      <span class="ln-label">{thread?.title ?? task?.title}</span>
      {#if thread?.handedFrom}<span class="ln-meta">{t("From {0}",[thread.handedFrom])}</span>{/if}
      {#if thread?.description}<span class="description">{thread.description}</span>
      {:else if task}<span class="ln-meta">{baseName(task.project)}</span>{/if}
      {#if thread?.due}<span class="ln-meta">{due(thread.due)}</span>{/if}
    </span>
    {#if thread?.blocked}<span class="ln-pill warn">{t("Blocked")}</span>{/if}
    {#if row.person}<span class="ln-pill active">{t("Waiting on you")}</span>
    {:else if thread?.waitingOn==="other"}<span class="ln-pill">{t("Waiting on others")}</span>
    {:else if task}<span class="ln-pill" class:warn={task.state==="failed"}>{taskLabel(task)}</span>{/if}
  </button>
{/snippet}
<div>
  {#each list.rows as row (row.id)}{@render entry(row)}{/each}
  {#if list.finished.length}
    <details>
      <summary>{t("Show finished")}</summary>
      {#each list.finished as row (row.id)}{@render entry(row)}{/each}
    </details>
  {/if}
</div>
{#if selected}
  {@const task=selected.task}
  <Sheet side title={selected.title} {close}>
    {#if selected.description}<div>{selected.description}</div>{/if}
    {#if selected.notes}<Markdown text={selected.notes}/>{/if}
    <div class="ln-copy">
      <strong class="ln-label">{t(kinds[selected.source.kind])}</strong>
      <span>{selected.source.quote}</span>
    </div>
    <div class="ln-meta">
      {#if selected.due}<div>{due(selected.due)}</div>{/if}
      <div>{t("Created {0}",[date(selected.createdAt)])}</div>
      <div>{t("Updated {0}",[date(selected.updatedAt)])}</div>
    </div>
    {#if task}<button class="st-btn" onclick={()=>lines.navigate(task.project,task.sessionId)}>{t("Open task")}</button>{/if}
    {#if lines.error}<span class="ln-error" role="alert">{lines.error}</span>{/if}
    {#if list.rows.some(r=>r.thread===selected)}
      {#if action}
        <form class="ln-stack" onsubmit={submit}>
          <label class="st-field">{t("Reason")}<input class="st-input" bind:value={reason}/></label>
          <div class="ln-row">
            <button type="button" class="st-btn" onclick={()=>action=undefined}>{t("Cancel")}</button>
            <button class="st-btn st-btn--primary">{action==="done"?t("Mark done"):t("Drop")}</button>
          </div>
        </form>
      {:else}
        <div class="ln-row">
          <button class="st-btn st-btn--primary" onclick={()=>action="done"}>{t("Mark done")}</button>
          <button class="st-btn st-btn--quiet" onclick={()=>action="cancelled"}>{t("Drop")}</button>
        </div>
      {/if}
    {/if}
  </Sheet>
{/if}
<style>
  .description {font-size:13px;color:var(--text-2);line-height:1.5}
  .ln-item .ln-copy {flex-basis:240px}
</style>
