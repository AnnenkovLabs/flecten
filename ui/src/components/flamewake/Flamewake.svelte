<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { RemoteStateSchema } from "../../../../shared/remote";
  import { getDesktop } from "../../lib/desktop";
  import { flamewake as fw } from "../../lib/flamewake/store.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import { browser } from "../../lib/remote/state.svelte";
  import Icon from "../Icon.svelte";

  let {onMenu,openNotes}:{onMenu:()=>void;openNotes:()=>void}=$props();
  let frame=$state<HTMLIFrameElement>();
  let background=$state(false);
  let focused=$state(document.hasFocus());
  let visible=$state(!document.hidden);
  let home=false;

  // The page is part of Flecten: the same origin, so the bridge can tell its window from any other.
  const src=new URL("flamewake/index.html",document.baseURI).href;

  onMount(()=>{
    fw.attach(frame??null,openNotes);
    const remote=getDesktop()?.remote;
    if(!remote) return;
    const update=(value:unknown)=>background=RemoteStateSchema.parse(value).background;
    void remote.state().then(update).catch(error=>fw.error=String(error));
    return remote.onState(update);
  });
  $effect(()=>fw.host({phone:phone.current,locale:i18n.locale,background}));
  $effect(()=>{
    if(browser) return;
    const next=!phone.current && fw.status==="on" && focused && visible;
    if(next!==home) void fw.send({type:"home",on:next});
    home=next;
  });
  onDestroy(()=>{
    fw.attach(null);
    if(home) void fw.send({type:"home",on:false});
  });
  // Focus moving into the iframe blurs this window for a moment, but the window still has it.
  const settle=()=>setTimeout(()=>focused=document.hasFocus());
  const enter=()=>frame?.contentWindow?.focus();
</script>
<svelte:window onfocus={()=>focused=true} onblur={settle}/>
<svelte:document onvisibilitychange={()=>visible=!document.hidden}/>
<section class="flamewake" aria-label={t("Flamewake")}>
  <iframe bind:this={frame} {src} title={t("Flamewake")} onload={enter}></iframe>
  {#if phone.current}
    <button class="st-icon-btn menu" aria-label={t("Show projects panel")} onclick={onMenu}><Icon name="menu" size={20}/></button>
  {/if}
</section>

<style>
  section {position:relative;display:flex;flex:1;min-height:0;background:#0B0706;border-radius:inherit}
  iframe {flex:1;width:100%;height:100%;min-height:0;border:0;border-radius:inherit;background:#0B0706}
  .menu {position:absolute;top:calc(6px + env(safe-area-inset-top));inset-inline-start:6px;width:44px;height:44px}
  @media(width < 720px){
    section {padding:env(safe-area-inset-top) 0 env(safe-area-inset-bottom)}
  }
</style>
