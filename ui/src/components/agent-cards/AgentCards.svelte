<script lang="ts">
  import { actionCard } from "../../lib/agent-cards/state";
  import type { MessageImage } from "../../lib/message-types";
  import type { RunAction } from "../../lib/types";
  import ChatCard from "./ChatCard.svelte";
  import FileCard from "./FileCard.svelte";
  import FindingsCard from "./FindingsCard.svelte";
  import ModuleCard from "./ModuleCard.svelte";

  interface Props {
    actions: readonly RunAction[];
    sessionId?: string | undefined;
    onOpenImage?: ((images: readonly MessageImage[], index: number) => void) | undefined;
  }
  let { actions, sessionId, onOpenImage }: Props = $props();
  const cards = $derived(
    actions.flatMap((action) => {
      const card = actionCard(action);
      return card ? [{ id: action.id, card }] : [];
    }),
  );
</script>

{#each cards as { id, card } (id)}
  {#if card.kind === "module_cards"}
    <ModuleCard {card} />
  {:else if card.kind === "file_cards"}
    <FileCard {card} {sessionId} {onOpenImage} />
  {:else if card.kind === "chat_card"}
    <ChatCard {card} />
  {:else if card.kind === "findings_card"}
    <FindingsCard {card} />
  {:else}
    <div class="chapter">
      <h3>{card.title}</h3>
      {#if card.summary}<p>{card.summary}</p>{/if}
    </div>
  {/if}
{/each}

<style>
  .chapter {
    margin-top: 24px;
  }

  h3 {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0;
    color: var(--text-2);
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  h3::after {
    content: "";
    flex: 1 1 32px;
    height: 1px;
    background: var(--line);
  }

  p {
    margin: 2px 0 0;
    color: var(--muted);
    font-size: 12.5px;
    overflow-wrap: anywhere;
  }
</style>
