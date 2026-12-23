<script lang="ts">
  import { navigateChoice } from "../../lib/kanban/selection";
  import { t } from "../../lib/i18n.svelte";
  import type { KanbanCard, KanbanColumn } from "../../lib/kanban/types";
  import Icon from "../Icon.svelte";

  interface Props {
    columns: KanbanColumn[];
    cards: KanbanCard[];
    currentCardId: string | null;
    cardTitle: string;
    value: string;
    onChange: (columnId: string) => void;
  }

  let { columns, cards, currentCardId, cardTitle, value, onChange }: Props = $props();

  function otherCount(columnId: string): number {
    return Math.min(
      3,
      cards.filter((c) => c.columnId === columnId && c.id !== currentCardId).length,
    );
  }
</script>

<div class="kb-stage-board" role="radiogroup" aria-label={t("Column")}>
  {#each columns as col, idx (col.id)}
    {@const active = col.id === value}
    {@const ghosts = otherCount(col.id)}
    {#if idx > 0}
      <span class="kb-stage-arrow" aria-hidden="true">
        <Icon name="chevron-right" size={12} />
      </span>
    {/if}
    <button
      type="button"
      class="kb-stage-lane"
      class:is-active={active}
      role="radio"
      aria-checked={active}
      data-tooltip={col.title}
      tabindex={active ? 0 : -1}
      onclick={() => onChange(col.id)}
      onkeydown={navigateChoice}
    >
      <span class="kb-stage-head">
        <span class="kb-col-dot role-{col.role}" aria-hidden="true"></span>
        <span class="kb-stage-title">{col.title}</span>
      </span>

      <span class="kb-stage-cards" aria-hidden="true">
        {#if active}
          <span class="kb-stage-pin">
            <span>{cardTitle.trim() || t("Task title")}</span>
          </span>
        {/if}
        {#each Array(ghosts) as _, gIdx (gIdx)}
          <span class="kb-stage-ghost"></span>
        {/each}
      </span>
    </button>
  {/each}
</div>
