<script lang="ts">
  import type { Snippet } from "svelte";
  import { longPress } from "../../lib/lines/gestures";
  import Markdown from "../Markdown.svelte";

  let {me=false,outline=false,caption,tooltip,text,children,actions,onHold}:{
    me?:boolean; outline?:boolean; caption?:string|undefined; tooltip?:string|undefined;
    text?:string; children?:Snippet; actions?:Snippet; onHold?:(node:HTMLElement)=>void;
  }=$props();
  let bubble:HTMLElement;
  function hold(node:HTMLElement) {
    if(onHold) return longPress(node,()=>onHold?.(bubble));
  }
</script>
<div class="wrap" class:me use:hold>
  {#if caption}<span class="caption ln-meta">{caption}</span>{/if}
  <div class="bubble" class:me class:outline bind:this={bubble} data-tooltip={tooltip}>
    {#if text!==undefined}<Markdown {text}/>{:else}{@render children?.()}{/if}
  </div>
  {@render actions?.()}
</div>
<style>
  .wrap {position:relative;width:fit-content;max-width:75%}
  .wrap.me {margin-inline-start:auto}
  .wrap:has(:global(pre),:global(table)) {max-width:100%}
  @media(width < 720px) {.wrap {max-width:85%}}
  .caption {display:block;margin:0 14px 3px}
  .bubble.me {white-space:pre-wrap}
  .me .caption {text-align:end}
  .wrap .bubble.me.outline {background:none;color:var(--text);border:1px solid var(--primary)}
</style>
