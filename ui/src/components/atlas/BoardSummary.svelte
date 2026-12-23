<script lang="ts">
  import type { AtlasBoard } from "../../../../shared/atlas";
  import { columnColor } from "../../lib/atlas/labels";
  import KindIcon from "./KindIcon.svelte";

  /** A board at a glance: how full each column is and what is being worked on. */
  let {board, onOpen}: {board: AtlasBoard; onOpen: () => void} = $props();
  const columns = $derived(board.columns.map((column, index) => ({
    ...column,
    color: columnColor(column.role, index),
    cards: board.cards.filter(card => card.status === column.id),
  })));
  const working = $derived(["active", "review"]
    .flatMap(role => columns.filter(column => column.role === role))
    .flatMap(column => column.cards.map(card => ({id: card.id, title: card.title, color: column.color})))
    .slice(0, 3));
</script>

<button type="button" class="at-card board" onclick={onOpen}>
  <span class="name"><KindIcon entry={{kind: "board", icon: board.icon}}/><span>{board.name}</span></span>
  <span class="bar" aria-hidden="true">
    {#each columns as column (column.id)}
      {#if column.cards.length}<span style:flex-grow={column.cards.length} style:background={column.color}></span>{/if}
    {/each}
  </span>
  <span class="counts">
    {#each columns as column (column.id)}
      <span><i style:background={column.color}></i>{column.title} <b>{column.cards.length}</b></span>
    {/each}
  </span>
  {#if working.length}
    <span class="tasks">
      {#each working as task (task.id)}<span><i style:background={task.color}></i><span>{task.title}</span></span>{/each}
    </span>
  {/if}
</button>

<style>
  .board { display: grid; gap: 12px; width: 100%; padding: 16px; text-align: start; }
  .name { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 15px; font-weight: 600; color: var(--text); }
  .name > span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bar { display: flex; gap: 2px; height: 6px; overflow: hidden; border-radius: 3px; background: var(--line-strong); }
  .bar span { flex-basis: 0; min-width: 6px; }
  .counts { display: flex; flex-wrap: wrap; gap: 4px 12px; font-size: 12px; color: var(--muted); }
  .counts > span { display: inline-flex; align-items: center; gap: 5px; }
  b { font-weight: 600; color: var(--text-2); }
  i { flex: none; width: 7px; height: 7px; border-radius: 50%; }
  .tasks { display: grid; gap: 6px; padding-top: 12px; border-top: 1px solid var(--line); font-size: 13px; color: var(--text-2); }
  .tasks > span { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .tasks span span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
