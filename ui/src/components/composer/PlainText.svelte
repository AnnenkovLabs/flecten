<script lang="ts">
  import type { CommandTag } from "../../lib/composer/command-tag";
  import { lineBlocks } from "../../lib/composer/prompt-document";
  import { linkMarkClass } from "../../lib/link-tags/marks";
  import { openLink } from "../../lib/link-tags/open";
  import { linkTag, splitLinks } from "../../lib/link-tags/tag";

  /** A message's literal text. A very long one is drawn in blocks, so it does not slow the chat. */
  let { text, command }: { text: string; command?: CommandTag | null } = $props();
  const blocks = $derived(lineBlocks(command ? text.slice(command.length) : text));

  function open(event: MouseEvent, href: string): void {
    event.preventDefault();
    openLink(href, event.ctrlKey || event.metaKey);
  }
</script>

{#snippet body(source: string)}{#each splitLinks(source) as part, index (index)}{@const tag = part.href === undefined ? null : linkTag(part.href)}{#if tag}<a class={["link-tag", linkMarkClass(tag.mark)]} href={part.href} data-tooltip={part.href} rel="noreferrer noopener" target="_blank" onclick={(event) => open(event, part.href ?? "")}>{tag.label}</a>{:else}{part.href ?? part.text}{/if}{/each}{/snippet}

{#if command}<span class={command.class}>{text.slice(0, command.length)}</span>{/if}{#if blocks.length === 1}{@render body(blocks[0]?.text ?? "")}{:else}{#each blocks as block, index (index)}<span class="bulk" style:--lines={block.lines}>{@render body(block.text)}</span>{/each}{/if}

<style>
  .bulk {
    display: block;
    content-visibility: auto;
    contain-intrinsic-block-size: auto calc(var(--lines) * 1lh);
  }
</style>
