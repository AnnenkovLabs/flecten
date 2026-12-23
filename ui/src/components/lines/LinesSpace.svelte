<script lang="ts">
  import type { LinesLineState } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { server } from "../../lib/server/store.svelte";
  import Icon from "../Icon.svelte";
  import Picture from "./Picture.svelte";
  import Chat from "./Chat.svelte";
  import "./lines.css";

  let {item,onCommand,onMenu}:{item:LinesLineState;onCommand:(name:string,args:string)=>void;onMenu?:(()=>void)|undefined}=$props();
  const lines=useLines();
  const line=$derived(item.line);
  const all=$derived(lines.data?.paused);
  // The computers of the server say which tasks wait for an offline one.
  $effect(()=>{if(server.online) void server.load()});
</script>

<section class="lines space">
  <header>
    {#if onMenu}<button class="st-icon-btn menu" aria-label={t("Show projects panel")} onclick={onMenu}><Icon name="menu" size={20}/></button>{/if}
    <button class="identity" data-tooltip={t("Settings")} onclick={()=>lines.settings(line.id)}>
      <Picture {line} size={48} activity={item.activity} paused={all || item.paused}/>
      <span class="name">{line.name}</span>
    </button>
    <button class="st-icon-btn gear" aria-label={t("Settings")} data-tooltip={t("Settings")} onclick={()=>lines.settings(line.id)}><Icon name="settings" size={18}/></button>
    {#if all || item.paused}
      <div class="note" role="status">
        {all?t("All lines are paused."):t("{0} is paused. Nothing runs in the background.",[line.name])}
        <button class="ln-link" onclick={()=>lines.send(all?{type:"lines.resume"}:{type:"lines.resume",lineId:line.id})}>{all?t("Resume all"):t("Resume")}</button>
      </div>
    {/if}
    {#if lines.error && !lines.sheet}<div role="alert" class="note ln-error">{lines.error}</div>{/if}
  </header>
  <Chat {item} {onCommand} />
</section>
<style>
  .space {position:relative;display:flex;flex-direction:column;flex:1;min-height:0;container-type:inline-size}
  header {position:absolute;z-index:2;inset:0 0 auto;display:grid;justify-items:center;gap:6px;padding:14px 56px 0;pointer-events:none;--picture-ring:var(--bg)}
  header > * {pointer-events:auto}
  .identity {display:grid;justify-items:center;gap:8px;max-width:100%;padding:4px 8px;border-radius:calc(14px * var(--round))}
  .name {max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding:2px 10px;border-radius:calc(12px * var(--round));background:var(--panel);color:var(--text-2);font-size:12px;font-weight:500}
  .menu,.gear {position:absolute;top:12px}
  .menu {inset-inline-start:12px}
  .gear {inset-inline-end:16px}
  .note {display:flex;align-items:center;gap:8px;padding:3px 12px;border-radius:calc(12px * var(--round));background:var(--raised);color:var(--text-2);font-size:12px}
  @media(width < 720px) {
    header {padding:calc(8px + env(safe-area-inset-top)) 52px 0}
    .menu,.gear {top:calc(8px + env(safe-area-inset-top))}
    .menu {inset-inline-start:4px}
    .gear {inset-inline-end:4px}
  }
</style>
