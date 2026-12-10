<script lang="ts">
  import { untrack } from "svelte";
  import type { SummaryDestination } from "../lib/markdown/summary-navigation";
  import { toolReferences } from "../lib/markdown/tool-references";
  import type { RunAction } from "../lib/types";
  import Markdown from "./Markdown.svelte";
  import RunActionRow from "./RunActionRow.svelte";
  let {
    text,
    tools = new Map(),
    streaming = false,
    onNavigate,
  }: {
    text: string;
    tools?: ReadonlyMap<string, RunAction>;
    streaming?: boolean;
    onNavigate?: ((destination: SummaryDestination) => void) | undefined;
  } = $props();
  const parts = $derived(toolReferences(text, new Set(tools.keys())));
  let animateFrom = $state(
    untrack(() => (streaming ? (parts.length <= 1 ? 0 : parts.length) : Number.POSITIVE_INFINITY)),
  );
  let wasStreaming = untrack(() => streaming);

  $effect(() => {
    if (streaming && !wasStreaming) animateFrom = parts.length;
    wasStreaming = streaming;
  });
</script>

{#each parts as part, index (index)}
  {#if part.kind === "markdown"}<Markdown text={part.text} {streaming} {onNavigate} />
  {:else}
    {@const action = tools.get(part.id)}
    {#if action}<div class="tool-mirror" class:is-entering={index >= animateFrom} data-tool-reference={part.id}><RunActionRow {action} /></div>{/if}
  {/if}
{/each}

<style>
  .tool-mirror {
    margin: 4px 0 4px -6px;
    font-size: 13px;
    text-wrap: wrap;
  }

  @keyframes tool-mirror-enter {
    from {
      opacity: 0;
      transform: translateY(10px);
      filter: blur(4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
      filter: blur(0);
    }
  }

  .tool-mirror.is-entering {
    animation: tool-mirror-enter 320ms var(--ease-soft, cubic-bezier(0.16, 1, 0.3, 1)) both;
  }

  @media (prefers-reduced-motion: reduce) {
    .tool-mirror.is-entering {
      animation: none;
    }
  }
</style>
