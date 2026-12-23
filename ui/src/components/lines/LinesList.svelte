<script lang="ts">
  import type { LinesLineState } from "../../../../shared/lines";
  import { onDestroy } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { activity } from "../../lib/lines/labels";
  import { useLines } from "../../lib/lines/store.svelte";
  import { phone } from "../../lib/phone.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import Picture from "./Picture.svelte";

  const lines=useLines();
  let anchor=$state<HTMLButtonElement>();
  let selected=$state("");
  let dragging="";
  let timer:ReturnType<typeof setTimeout>;
  let held=false;
  const menu=$derived(lines.find(selected));
  function close() { selected=""; }
  function context(node:HTMLButtonElement,id:string) {
    clearTimeout(timer); anchor=node; selected=id;
  }
  function reorder(id:string) {
    const ids=lines.list.map(l=>l.line.id);
    if(!dragging || dragging===id) return;
    const index=ids.indexOf(id);
    ids.splice(ids.indexOf(dragging),1);
    ids.splice(index,0,dragging);
    void lines.send({type:"lines.line.reorder",ids});
  }
  onDestroy(()=>clearTimeout(timer));
</script>

{#snippet row(item:LinesLineState)}
  {@const id=item.line.id}
  <button class="row" aria-current={!lines.inbox && lines.current?.line.id===id ? "page" : undefined} aria-haspopup="menu"
    draggable={!phone.current}
    ondragstart={e=>{dragging=id;e.dataTransfer?.setData("text/plain",id)}}
    ondragend={()=>dragging=""} ondragover={e=>e.preventDefault()} ondrop={e=>{e.preventDefault();reorder(id)}}
    oncontextmenu={e=>{e.preventDefault();context(e.currentTarget,id)}}
    onpointerdown={e=>{
      held=false;
      const node=e.currentTarget;
      if(e.pointerType==="touch") timer=setTimeout(()=>{held=true;context(node,id)},500);
    }}
    onpointerup={()=>clearTimeout(timer)} onpointercancel={()=>clearTimeout(timer)}
    onclick={()=>{if(!held) void lines.open(item.sessionId);held=false}}>
    <Picture line={item.line} size={24} activity={item.activity} paused={item.paused}/>
    <span class="copy">
      <span class="name">{item.line.name}</span>
      <span class="doing">{item.doing ?? t(activity[item.activity])}</span>
    </span>
    {#if lines.unread(item)}<span class="dot" role="img" aria-label={t("Unread")}></span>{/if}
  </button>
{/snippet}
<nav class="lines-list" aria-label={t("Lines")}>
  <button class="row inbox" aria-current={lines.inbox ? "page" : undefined} onclick={()=>lines.showInbox()}>
    <span class="icon-slot"><Icon name="inbox" size={15}/></span>
    <span class="name">{t("Waiting for you")}</span>
    {#if lines.data?.inbox.length}<span class="count">{lines.data.inbox.length}</span>{/if}
  </button>
  {#each lines.list as item (item.line.id)}{@render row(item)}{/each}
  <button class="row new" onclick={()=>lines.sheet="new"}>
    <span class="icon-slot"><Icon name="plus" size={15}/></span>
    <span class="name">{t("New line")}</span>
  </button>
</nav>
{#if menu && anchor}
  <FloatingMenu role="menu" {anchor} menuOpener={anchor} label={menu.line.name} width={200} onClose={close}>
    <div class="sidebar-action-list">
      <button role="menuitem" tabindex="-1" onclick={()=>{lines.settings(selected);close()}}><Icon name="settings"/>{t("Settings")}</button>
      <button role="menuitem" tabindex="-1" onclick={()=>{void lines.send({type:menu.paused?"lines.resume":"lines.pause",lineId:selected});close()}}>{menu.paused?t("Resume"):t("Pause")}</button>
      <button role="menuitem" tabindex="-1" onclick={()=>{lines.read(menu);close()}}>{t("Mark as read")}</button>
      {#if lines.list.length>1}<button role="menuitem" tabindex="-1" onclick={()=>{lines.settings(selected,true);close()}}><Icon name="trash"/>{t("Delete")}</button>{/if}
    </div>
  </FloatingMenu>
{/if}
<style>
  .lines-list {
    display:flex;flex-direction:column;gap:2px;flex:1;min-height:0;padding:8px 6px;overflow-x:hidden;overflow-y:auto;
    border-radius:var(--side-well-radius,calc(12px * var(--round)));background:var(--side-well-deep,#090909);
    box-shadow:var(--side-well-deep-shadow,inset 0 3px 8px rgba(0,0,0,.52),inset 0 0 0 1px rgba(0,0,0,.48));
  }
  .row {
    display:flex;align-items:center;gap:10px;flex:none;width:100%;min-width:0;min-height:max(var(--side-row-h,30px),var(--control-sm-h));
    padding:6px 8px;border-radius:calc(6px * var(--round));color:var(--text-2);font-size:13px;text-align:start;
    transition:background 140ms var(--ease),color 140ms var(--ease);
  }
  .row:hover {background:rgba(240,239,237,.04);color:var(--text)}
  .row[aria-current=page] {background:var(--raised);color:var(--text)}
  .icon-slot {display:grid;place-items:center;width:24px;flex:none;color:var(--muted)}
  .copy {display:grid;min-width:0;flex:1}
  .name,.doing {overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .name {flex:1;min-width:0}
  .copy .name {color:var(--text);font-weight:500}
  .doing {color:var(--muted);font-size:12px}
  .dot {width:8px;height:8px;flex:none;border-radius:50%;background:var(--lines)}
  .count {flex:none;min-width:16px;padding:1px 5px;border-radius:calc(8px * var(--round));background:var(--lines);color:var(--on-lines);font-size:11px;font-weight:600;line-height:14px;text-align:center}
  .new {margin-top:6px}
</style>
