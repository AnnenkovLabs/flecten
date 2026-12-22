<script lang="ts">
  import { onMount,tick,untrack } from "svelte";
  import type { LinesLineState } from "../../../../shared/lines";
  import type { BubbleRow } from "../../lib/lines/bubbles";
  import { saysAfter } from "../../lib/new-line";
  import { NewLine, openAtLine, watchReading } from "../../lib/new-line.svelte";
  import ChatLog from "../chat/ChatLog.svelte";
  import ChatSlot from "../chat/ChatSlot.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import type { MessageImage } from "../../lib/message-types";
  import { t } from "../../lib/i18n.svelte";
  import ImageLightboxModal from "../image-viewer/ImageLightboxModal.svelte";
  import LineRow from "./LineRow.svelte";

  let {item,rows,thinking,onRepeat}:{item:LinesLineState;rows:BubbleRow[];thinking:boolean;onRepeat:(prompt?:string)=>void}=$props();
  const lines=useLines();
  let scroller=$state<HTMLElement>();
  let lightbox=$state<{images:readonly MessageImage[];index:number}|null>(null);
  let ready=$state(false);
  onMount(()=>{requestAnimationFrame(()=>ready=true)});

  const newLine=new NewLine();
  const items=$derived(rows.map(row=>row.item));
  let reading:ReturnType<typeof watchReading>|undefined;
  let atEnd=true;
  let placing=false;
  function watching(){lines.watching=atEnd&&document.hasFocus()?item.line.id:""}
  $effect(()=>{
    const node=scroller;
    if(!node) return;
    const onScroll=()=>{atEnd=node.scrollHeight-node.scrollTop-node.clientHeight<72;untrack(watching)};
    node.addEventListener("scroll",onScroll,{passive:true});
    reading=watchReading(node,".column > [data-id]",()=>newLine.refocus(items,item.unread),row=>{
      if(placing || lines.run.activeTask!==item.sessionId) return;
      const seen=newLine.read(items,items.findIndex(entry=>entry.id===row.dataset.id));
      if(seen!==undefined) lines.read(item,saysAfter(items,seen));
    });
    return()=>{reading?.destroy();node.removeEventListener("scroll",onScroll);lines.watching=""};
  });
  async function place(node:HTMLElement,chat:string){
    placing=true;
    const scrolled=()=>node.dispatchEvent(new Event("scroll"));
    await openAtLine({
      scroller:node,
      row:()=>node.querySelector(`[data-id="${CSS.escape(newLine.at??"")}"]`),
      stale:()=>chat!==item.sessionId||!newLine.at,
      toEnd:()=>{node.scrollTop=node.scrollHeight;scrolled()},
      reveal:()=>{},
      moved:scrolled,
    });
    placing=false;
    reading?.check();
  }
  $effect(()=>{
    const chat=item.sessionId;
    const unread=item.unread;
    const list=items;
    const node=scroller;
    if(!node) return;
    untrack(()=>{
      if(lines.run.activeTask!==chat) return;
      watching();
      if(newLine.update(chat,list,atEnd&&document.hasFocus(),unread)) void place(node,chat);
      reading?.check();
    });
  });
  $effect(()=>{
    const id=lines.jump;
    if(!id || !scroller) return;
    lines.jump="";
    void tick().then(()=>{
      const target=scroller?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`);
      if(!target) return;
      const reduce=globalThis.matchMedia("(prefers-reduced-motion: reduce)").matches;
      target.scrollIntoView({block:"center",behavior:reduce?"auto":"smooth"});
      target.classList.add("hit");
      setTimeout(()=>target.classList.remove("hit"),1400);
    });
  });
</script>
<svelte:window onblur={()=>lines.watching=""} onfocus={watching}/>
<div class="sr-only" role="status">{newLine.at?t("New messages"):""}</div>
<ChatLog label={item.line.name} busy={thinking} bind:scroller>
    {#each rows as row (row.item.id)}
      <ChatSlot gap={row.gap} id={row.item.id} at={row.stamp} enter={ready} unreadAbove={row.item.id===newLine.at}>
        <LineRow {row} {onRepeat} onImage={(images,index)=>lightbox={images,index}}/>
      </ChatSlot>
    {/each}
    {#if thinking}
      <ChatSlot gap={rows.at(-1)?.side==="line"?"tight":"wide"} enter={ready}>
        <div class="bubble typing" role="status" aria-label={t("Thinking")}><i></i><i></i><i></i></div>
      </ChatSlot>
    {/if}
</ChatLog>
{#if lightbox}
  <ImageLightboxModal images={lightbox.images} initialIndex={lightbox.index} sessionId={item.sessionId} onClose={()=>lightbox=null}/>
{/if}
<style>
  .typing {display:flex;gap:4px;align-items:center;width:fit-content;padding-block:14px}
  .typing i {width:7px;height:7px;border-radius:50%;background:var(--muted);animation:pulse 1.2s ease-in-out infinite}
  .typing i:nth-child(2) {animation-delay:.16s}
  .typing i:nth-child(3) {animation-delay:.32s}
  @keyframes pulse {0%,60%,100% {opacity:.35}30% {opacity:1}}
  @media(prefers-reduced-motion:reduce) {.typing i {animation:none;opacity:.6}}
</style>
