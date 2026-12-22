<script lang="ts">
  import { lineBlocks } from "../../lib/composer/prompt-document";

  /** A message's literal text. A very long one is drawn in blocks, so it does not slow the chat. */
  let { text }: { text: string } = $props();
  const blocks = $derived(lineBlocks(text));
</script>

{#if blocks.length === 1}{text}{:else}{#each blocks as block, index (index)}<span class="bulk" style:--lines={block.lines}>{block.text}</span>{/each}{/if}

<style>
  .bulk {
    display: block;
    content-visibility: auto;
    contain-intrinsic-block-size: auto calc(var(--lines) * 1lh);
  }
</style>
