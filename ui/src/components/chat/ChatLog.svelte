<script lang="ts">
  import type { Snippet } from "svelte";
  import { stickToEnd } from "../../lib/lines/gestures";

  let {label,busy=false,scroller=$bindable(),children}:{
    label:string; busy?:boolean; scroller?:HTMLElement|undefined; children:Snippet;
  }=$props();
</script>
<div class="scroller" role="log" aria-label={label} aria-busy={busy||undefined} tabindex="-1" bind:this={scroller} use:stickToEnd>
  <div class="column">{@render children()}</div>
</div>
<style>
  .scroller {flex:1;min-height:0;overflow-y:auto;overflow-anchor:none;scrollbar-gutter:stable both-edges;mask-image:var(--chat-mask,linear-gradient(to bottom,transparent 0,transparent 8px,#000 96px))}
  .column {max-width:calc(var(--content-w) - 10px);margin-inline:auto;padding:var(--chat-top,120px) 20px 16px}
  @media(width < 720px) {.scroller {scrollbar-gutter:auto}.column {padding:var(--chat-top,76px) 12px 12px}}
</style>
