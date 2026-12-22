<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { prefersReducedMotion } from "../../lib/motion";

  let {emoji,by}:{emoji:string|undefined;by:string}=$props();
  // A short spring out of the bubble's corner, and a plain scale back into it.
  function pop(_:Element,{spring=false}={}) {
    const from=0.2;
    return {
      duration:prefersReducedMotion()?0:spring?260:140,
      easing:(x:number)=>spring?1+2.7*(x-1)**3+1.7*(x-1)**2:x,
      css:(x:number)=>`scale:${from+(1-from)*x};opacity:${Math.min(1,x*2)}`,
    };
  }
</script>
{#key emoji}
  {#if emoji}
    <span class="reaction" role="img" aria-label={t("{0} reacted with {1}",[by,emoji])} data-tooltip={by} in:pop={{spring:true}} out:pop>{emoji}</span>
  {/if}
{/key}
<style>
  /* Half over the upper left corner; the ring of the background cuts it out of the bubble. */
  .reaction {position:absolute;top:-13px;left:-17px;display:grid;place-items:center;width:28px;height:28px;border-radius:50%;background:var(--raised);box-shadow:0 0 0 2px var(--bg);font-size:16px;line-height:1;transform-origin:75% 75%;user-select:none}
</style>
