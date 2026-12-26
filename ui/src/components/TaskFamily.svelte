<script module lang="ts">
  import { SvelteMap } from "svelte/reactivity";

  /** Manual folds, kept until the app restarts. */
  const folds = new SvelteMap<string, boolean>();
</script>

<script lang="ts">
  import type { PlaceMark } from "../lib/computers/status";
  import { t } from "../lib/i18n.svelte";
  import { familyExpanded, type TaskFamily } from "../lib/task-families";
  import MorphIcon from "./MorphIcon.svelte";
  import TaskRow, { type TaskRowLook } from "./TaskRow.svelte";

  interface Props {
    family: TaskFamily;
    activeTask: string;
    searching: boolean;
    actions: boolean;
    onSelect: (id: string) => void;
    onRename: (id: string, title: string) => void;
    onDelete: (id: string) => void;
    /** Set for a family of another computer that no folder row speaks for. */
    place?: PlaceMark | undefined;
    look?: TaskRowLook | undefined;
  }

  let { family, activeTask, searching, actions, onSelect, onRename, onDelete, place, look }: Props = $props();
  const id = $derived(family.task.id);
  const count = $derived(family.led.length);
  const expanded = $derived(familyExpanded(family, activeTask, folds.get(id), searching));
  const waiting = $derived(!expanded && family.led.some((task) => task.status === "waiting"));
  const label = $derived(t(expanded ? "Hide {0} chats" : "Show {0} chats", [count]));
</script>

{#snippet toggle()}
  {#if count}
    <button class="led-toggle" class:waiting type="button" disabled={searching}
      aria-expanded={expanded}
      aria-label={waiting ? `${label}, ${t("Awaiting a decision")}` : label}
      data-tooltip={label} onclick={() => folds.set(id, !expanded)}>
      <span>{count}</span>
      <span class="led-chevron" class:is-open={expanded} aria-hidden="true">
        <MorphIcon name={waiting ? "key" : "chevron-right"} size={12} />
      </span>
    </button>
  {/if}
{/snippet}

<TaskRow task={family.task} active={family.task.id === activeTask} {actions} {onSelect} {onRename}
  {onDelete} {place} {look} trailing={toggle} />
{#if expanded}
  {#each family.led as task (task.id)}
    <TaskRow {task} led active={task.id === activeTask} {actions} {onSelect} {onRename} {onDelete}
      look={look && { instant: look.instant }}
      place={place && { ...place, tag: undefined }} />
  {/each}
{/if}

<style>
  .led-toggle {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 2px;
    min-width: max(var(--task-row-height, var(--control-h)), var(--control-sm-h));
    height: max(var(--task-row-height, var(--control-h)), var(--control-sm-h));
    padding-inline: 4px;
    border-radius: calc(7px * var(--round));
    color: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    transition: background-color var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
  }

  .led-toggle:enabled:hover {
    background: var(--raised-hover);
    color: var(--text);
  }

  .led-toggle:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
  .led-toggle.waiting:enabled { color: var(--warning); }

  .led-chevron {
    display: grid;
    place-items: center;
    transition: transform 180ms var(--ease);
  }

  .led-chevron.is-open { transform: rotate(90deg); }
</style>
