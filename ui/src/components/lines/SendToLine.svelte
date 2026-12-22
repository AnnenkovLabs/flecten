<script lang="ts">
  import { onMount,untrack } from "svelte";
  import type { LinesContext } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import { useLines,messageOrigin } from "../../lib/lines/store.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Picture from "./Picture.svelte";
  import "./lines.css";

  let {share}:{share:{anchor:HTMLElement;context:LinesContext}}=$props();
  const lines=useLines();
  const choices=$derived(lines.list.toSorted((a,b)=>Number(b.line.id===lines.lastLine)-Number(a.line.id===lines.lastLine)));
  let lineId=$state(untrack(()=>choices[0]?.line.id??""));
  let text=$state("");
  let input:HTMLTextAreaElement;
  let sending=$state(false);
  let error=$state("");
  onMount(()=>{requestAnimationFrame(()=>input.focus())});
  function close(){lines.share=undefined;}
  async function send(){
    sending=true;
    const context={project:lines.run.info?.projectRoot??undefined,...share.context};
    if(await lines.send({type:"lines.send",lineId,context:[context],text,origin:messageOrigin()})){
      lines.lastLine=lineId;
      close();
    }else error=lines.error;
    sending=false;
  }
</script>

<FloatingMenu anchor={share.anchor} label={t("Send to line")} width={360} maxHeight={440} align="end" onClose={close}>
  <form class="lines ln-stack" onsubmit={e=>{e.preventDefault();void send()}}>
    <strong class="ln-label">{t("Send to line")}</strong>
    <div class="ln-segments">
      {#each choices as {line}}
        <button class="ln-row" type="button" aria-pressed={lineId===line.id} onclick={()=>lineId=line.id}><Picture {line} size={20}/>{line.name}</button>
      {/each}
    </div>
    <div class="ln-meta">{share.context.text}</div>
    <textarea class="st-textarea" aria-label={t("Note")} placeholder={t("Note")} rows="2" bind:this={input} bind:value={text}></textarea>
    {#if error}<span class="ln-error" role="alert">{error}</span>{/if}
    <button class="st-btn st-btn--primary" disabled={sending || !lineId}>{t("Send")}</button>
  </form>
</FloatingMenu>
<style>
  form {padding:16px;overflow:auto}
  .ln-segments button {flex-wrap:nowrap}
  .ln-meta {display:-webkit-box;-webkit-line-clamp:4;line-clamp:4;-webkit-box-orient:vertical;overflow:hidden;white-space:pre-wrap;overflow-wrap:anywhere;flex:none}
  .st-btn {align-self:flex-end}
</style>
