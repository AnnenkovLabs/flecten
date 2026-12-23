<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { moveInList } from "../lib/settings/navigation";

  interface MinimapTurn {
    row: number;
    id: string;
    label: string;
  }

  interface Props {
    turns: MinimapTurn[];
    row: number;
    atEnd: boolean;
    onSelect: (id: string) => void;
  }

  let { turns, row, atEnd, onSelect }: Props = $props();
  let rail = $state<HTMLElement>();
  let height = $state(0);
  const activeId = $derived(
    (atEnd ? turns.at(-1) : turns.findLast((turn) => turn.row <= row))?.id ?? turns[0]?.id,
  );

  // Track the actual reading row, not the overscan mounted above it. Keep long rails
  // independent of the transcript so they never add phantom scrollable space to it.
  $effect(() => {
    if (!rail || !activeId || !height || rail.scrollHeight <= height) return;
    const mark = rail.querySelector<HTMLElement>('[aria-current="location"]');
    if (!mark) return;
    const bottom = mark.offsetTop + mark.offsetHeight;
    if (mark.offsetTop < rail.scrollTop) rail.scrollTop = mark.offsetTop;
    else if (bottom > rail.scrollTop + height) rail.scrollTop = bottom - height;
  });
</script>

{#if turns.length >= 2}
  <nav class="minimap" data-private bind:this={rail} bind:clientHeight={height} aria-label={t("Conversation")}>
    {#each turns as turn, index (turn.id)}
      <button
        class="minimap-tick"
        class:is-active={turn.id === activeId}
        type="button"
        aria-label={`${index + 1}. ${turn.label}`}
        aria-current={turn.id === activeId ? "location" : undefined}
        tabindex={turn.id === activeId ? 0 : -1}
        data-tooltip={turn.label}
        data-tooltip-side="right"
        onkeydown={(event) => moveInList(event, rail ?? null, ".minimap-tick")}
        onclick={() => onSelect(turn.id)}
      >
        <span class="minimap-bar" aria-hidden="true"></span>
      </button>
    {/each}
  </nav>
{/if}

<style>
  .minimap {
    position: absolute;
    top: 50%;
    z-index: 3;
    right: 10px;
    display: none;
    flex-direction: column;
    align-items: flex-end;
    max-height: calc(100% - 112px);
    overflow-y: auto;
    scrollbar-width: none;
    transform: translateY(-50%);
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
    flex: none;
    width: 28px;
    height: 28px;
    padding-right: 4px;
    border-radius: calc(6px * var(--round));
    outline-offset: -2px;
  }

  .minimap-bar {
    width: 10px;
    height: 2px;
    border-radius: 999px;
    background: var(--muted);
    transition:
      width 140ms var(--ease),
      background-color 140ms var(--ease);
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

  @media (pointer: coarse) {
    .minimap-tick { width: 44px; height: 44px; }
  }
</style>
