<script lang="ts">
  import type { BubbleRow } from "../../lib/lines/bubbles";
  import Bubble from "../chat/Bubble.svelte";
  import { date } from "../../lib/lines/labels";
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import { splitMessageImages } from "../../lib/message-images";
  import type { MessageImage } from "../../lib/message-types";
  import Icon from "../Icon.svelte";
  import ChatCard from "./ChatCard.svelte";
  import ErrorBubble from "./ErrorBubble.svelte";
  import MessageActions from "./MessageActions.svelte";
  import { formattedDoc } from "../../lib/composer/prompt-document";
  import PlainText from "../composer/PlainText.svelte";
  import RichText from "../composer/RichText.svelte";
  import Reaction from "./Reaction.svelte";

  let {row,onRepeat,onImage}:{row:BubbleRow;onRepeat:(prompt?:string)=>void;onImage:(images:readonly MessageImage[],index:number)=>void}=$props();
  const lines=useLines();
  const item=$derived(row.item);
  const line=$derived(lines.current);
  const reaction=$derived(item.kind==="message" && item.messageId?line?.reactions[item.messageId]:undefined);
  const when=$derived("at" in item && item.at?date(item.at):undefined);
  const via=$derived(item.kind==="answer" && item.lineCard?.kind==="say"?(item.lineCard.result.channels??[]).map(c=>t("via {0}",[c])):[]);
  const tooltip=$derived([when,...via].filter(Boolean).join(" · ")||undefined);
  let menu=$state<MessageActions>();
</script>

{#if item.kind==="message"}
  {@const parsed=splitMessageImages(item.text,item.images)}
  {@const rich=formattedDoc(item.text)}
  <Bubble me tooltip={when}>
    {#if rich}<RichText doc={rich} onImage={path=>onImage(parsed.gallery,Math.max(0,parsed.gallery.findIndex(image=>image.path===path)))}/>{/if}{#each rich ? [] : parsed.segments as segment}
      {#if segment.kind==="text"}<PlainText text={segment.text}/>{:else}
        <button class="chip" onclick={()=>onImage(parsed.gallery,segment.index)}><Icon name="image" size={13}/>{segment.image.label}</button>
      {/if}
    {/each}
    {#each parsed.trailing as entry}
      <button class="chip" onclick={()=>onImage(parsed.gallery,entry.index)}><Icon name="image" size={13}/>{entry.image.label}</button>
    {/each}
    {#snippet actions()}<Reaction emoji={reaction} by={line?.line.name??""}/>{/snippet}
  </Bubble>
{:else if item.kind==="error"}
  <ErrorBubble {item} {onRepeat}/>
{:else if item.kind==="answer" && item.lineCard}
  {@const card=item.lineCard}
  {#if card.kind==="say" && line}
    <Bubble {tooltip} text={card.text} caption={row.caption?"↳ "+row.caption:undefined} onHold={node=>menu?.open(node)}>
      {#snippet actions()}
      <MessageActions bind:this={menu} lineId={line.line.id} id={card.id} initial={card.result.feedback}
        proactive={card.result.proactive} entry={card.result.proactive?(line.journal.find(e=>e.toolCallId===card.id)??card.result.journal):undefined}/>
      {/snippet}
    </Bubble>
  {:else}
    <ChatCard {card}/>
  {/if}
{/if}
<style>
  .chip {min-width:0 !important;min-height:0 !important;display:inline-flex;align-items:center;gap:4px;margin:1px 2px;padding:1px 8px 1px 6px;border-radius:calc(10px * var(--round));background:color-mix(in srgb,var(--on-lines) 14%,transparent);font-size:.9em}
  .chip:focus-visible {outline:2px solid var(--on-lines);outline-offset:1px}
</style>
