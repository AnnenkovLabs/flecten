<script lang="ts">
  import { t } from "../lib/i18n.svelte";

  export interface MinimapTurn {
    id: string;
    label: string;
  }

  interface Props {
    turns: MinimapTurn[];
    activeId: string;
    onSelect: (id: string) => void;
  }

  let { turns, activeId, onSelect }: Props = $props();
</script>

{#if turns.length >= 2}
  <nav class="minimap" aria-label={t("Conversation")}>
    {#each turns as turn, index (turn.id)}
      <button
        class="minimap-tick"
        class:is-active={turn.id === activeId}
        type="button"
        aria-label={`${index + 1}. ${turn.label}`}
        data-tooltip={turn.label}
        onclick={() => onSelect(turn.id)}
      >
        <span class="minimap-bar" aria-hidden="true"></span>
      </button>
    {/each}
  </nav>
{/if}

<style>
  .minimap {
    position: sticky;
    top: 50%;
    z-index: 3;
    float: right;
    display: none;
    flex-direction: column;
    align-items: flex-end;
    gap: 2px;
    width: 0;
    height: 0;
    overflow: visible;
    transform: translate(-14px, -50%);
  }

  @media (min-width: 1120px) {
    .minimap {
      display: flex;
    }
  }

  .minimap-tick {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    width: 24px;
    height: 12px;
    padding-right: 2px;
  }

  .minimap-bar {
    width: 10px;
    height: 2px;
    border-radius: 999px;
    background: rgba(240, 239, 237, 0.18);
    transition:
      width 140ms var(--ease),
      background 140ms var(--ease);
  }

  .minimap-tick:hover .minimap-bar,
  .minimap-tick:focus-visible .minimap-bar {
    width: 18px;
    background: var(--text-2);
  }

  .minimap-tick.is-active .minimap-bar {
    width: 16px;
    background: var(--primary);
  }
</style>
