<script lang="ts">
  import type { Snippet } from "svelte";
  import { date,time } from "../../lib/lines/labels";
  import NewLine from "../NewLine.svelte";

  let {gap,id,at,enter=false,unreadAbove=false,children}:{
    gap:"none"|"tight"|"wide"; id?:string; at?:string|undefined; enter?:boolean; unreadAbove?:boolean; children:Snippet;
  }=$props();
  function appear(node:HTMLElement){if(enter) node.classList.add("enter")}
  function stamp(at:string){return new Date(at).toDateString()===new Date().toDateString()?time(at):date(at)}
</script>
<div class="slot {gap}" data-id={id} use:appear>
  {#if unreadAbove}<NewLine />{/if}
  {#if at}<time class="stamp ln-meta" datetime={at}>{stamp(at)}</time>{/if}
  {@render children()}
</div>
<style>
  /* Paint containment keeps long chats cheap; the padding leaves room for tapbacks and the jump outline. */
  .slot {position:relative;--new-line:var(--lines);content-visibility:auto;contain-intrinsic-size:auto 48px;padding-block:14px 6px;margin-bottom:-6px}
  .slot :global(.new-line) {top:6px}
  .slot.tight {margin-top:-10px}
  .slot.wide {margin-top:0}
  .slot.none {margin-top:-4px}
  .stamp {display:block;text-align:center;margin:18px 0 12px;font-size:11px}
  :global(.slot.enter) {animation:enter 220ms var(--ease) both}
  :global(.slot.hit) {outline:2px solid var(--lines);outline-offset:4px;border-radius:calc(18px * var(--round));transition:outline-color 1s}
  @keyframes enter {from {opacity:0;transform:translateY(6px)}}
  @media(prefers-reduced-motion:reduce) {:global(.slot.enter) {animation:none}}
</style>
