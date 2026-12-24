<script lang="ts">
  import type { Snippet } from "svelte";
  import { modal } from "../../lib/modal";
  import { overlayPresence } from "../../lib/overlay-presence";
  import { phone } from "../../lib/phone.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import "../settings-surface.css";
  import "./lines.css";
  let {title,close,children,actions,side=false}:{title:string;close:()=>void;children:Snippet;actions?:Snippet;side?:boolean}=$props();
</script>
<dialog class="lines st-dialog" class:side aria-label={title} use:modal transition:overlayPresence|global
  oncancel={e=>{e.preventDefault();close()}}>
  <header class="ln-row">
    {#if phone.current}<button class="st-icon-btn" aria-label={t("Back")} onclick={close}><Icon name="back"/></button>{:else}<Icon name="lines" size={20}/>{/if}
    <h2 class="ln-title">{title}</h2>
    {#if !phone.current}<button class="st-icon-btn" aria-label={t("Close")} onclick={close}><Icon name="x"/></button>{/if}
  </header>
  <div class="body ln-stack">{@render children()}</div>
  {#if actions}<footer class="ln-row">{@render actions()}</footer>{/if}
</dialog>
<style>
  dialog {display:flex;flex-direction:column;width:min(540px,100vw - 32px);max-height:calc(100dvh - 40px);min-height:0;padding:0;border:1px solid var(--line-strong);border-radius:calc(14px * var(--round));background:var(--surface);overflow:hidden}
  dialog.side {margin:0 0 0 auto;height:100dvh;max-height:100dvh;border-radius:0;width:min(456px,100vw)}
  header,footer {padding:12px 20px;flex:none;color:var(--primary)}
  header {border-bottom:1px solid var(--line)}
  header h2 {flex:1;overflow-wrap:anywhere}
  footer {border-top:1px solid var(--line);justify-content:flex-end}
  .body {padding:20px;min-height:0;overflow:auto}
  .body > :global(*) {flex:none}
  @media(width < 720px) {
    dialog,dialog.side {width:100%;height:100dvh;max-height:none;max-width:none;border:none;border-radius:0}
    header {padding:calc(4px + env(safe-area-inset-top)) 8px 4px}
    .body {padding:16px;flex:1;scrollbar-width:none}
    footer {padding:8px 16px calc(8px + env(safe-area-inset-bottom))}
  }
</style>
