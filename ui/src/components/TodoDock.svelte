<script lang="ts">
  import { slide } from "svelte/transition";
  import { appearance } from "../lib/appearance.svelte";
  import { reducedMotion } from "../lib/media.svelte";
  import { t } from "../lib/i18n.svelte";
  import { themeState } from "../lib/theme.svelte";
  import { expandable } from "../lib/motion";
  import { type TodoEntry, todoProgress } from "../lib/run/todos";
  import TaskProgressBar from "./TaskProgressBar.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    items: TodoEntry[];
    busy: boolean;
    progress: import("../lib/run/progress.svelte").ProgressView;
  }

  let { items, busy, progress: task }: Props = $props();
  let expanded = $state(false);
  let wasAllDone = false;

  /** Flexure estimates the work only while there is work. */
  const snapshot = $derived(busy || themeState.current !== "flexure" ? appearance.showTaskProgress ? task.current : undefined : undefined);
  const progress = $derived(todoProgress(items));
  const ratio = $derived(progress.total > 0 ? progress.completed / progress.total : 0);
  const ringCircumference = 2 * Math.PI * 6;
  const ringOffset = $derived(ringCircumference * (1 - ratio));
  const headline = $derived(
    progress.active?.content ??
      progress.next?.content ??
      (progress.allDone ? t("All steps completed") : t("Checklist")),
  );

  $effect(() => {
    // The hidden bar has no exit timer. Discard outcomes that would otherwise
    // flash when the user enables the bar again, while retaining live snapshots.
    if (!appearance.showTaskProgress) task.dismiss();
  });

  $effect(() => {
    const settled = progress.allDone && !busy;
    if (settled && !wasAllDone) expanded = false;
    wasAllDone = settled;
  });
</script>

{#if snapshot || items.length > 0}
  <aside
    class="todo-dock"
    class:tracking={snapshot}
    aria-label={snapshot ? t("Task progress") : t("Task checklist")}
    out:slide={{ duration: reducedMotion.current ? 0 : 180 }}
  >
    <div class:todo-shell={!snapshot} class:is-open={expanded}>
      {#if snapshot}
        {#key snapshot.taskId}
          <TaskProgressBar
            {snapshot}
            view={task}
            {expanded}
            toggle={items.length ? () => (expanded = !expanded) : undefined}
          />
        {/key}
      {:else}
        <button
          class="todo-bar"
          type="button"
          aria-expanded={expanded}
          onclick={() => (expanded = !expanded)}
        >
          <span class="todo-ring" aria-hidden="true">
            <svg viewBox="0 0 16 16" width="15" height="15">
              <circle class="ring-track" cx="8" cy="8" r="6" />
              <circle
                class="ring-fill"
                class:is-done={progress.allDone}
                cx="8"
                cy="8"
                r="6"
                stroke-dasharray={ringCircumference}
                stroke-dashoffset={ringOffset}
              />
            </svg>
          </span>
          <span class="todo-count">{progress.completed}/{progress.total}</span>
          <span class="todo-headline" class:is-done={progress.allDone}>{headline}</span>
          <span class="todo-chevron" class:is-open={expanded} aria-hidden="true">
            <Icon name="chevron-right" size={12} />
          </span>
        </button>
      {/if}
      {#if items.length}
        <div class="todo-body" use:expandable={expanded}>
          <ul class="todo-list">
            {#each items as entry, idx (`${idx}:${entry.content}`)}
              <li class="todo-row" class:is-active={entry.status === "in_progress"} class:is-done={entry.status === "completed" || entry.status === "cancelled"}>
                <span class="todo-glyph" aria-hidden="true">
                  {#if entry.status === "completed"}
                    <span class="glyph-check"><Icon name="check" size={12} stroke={2.2} /></span>
                  {:else if entry.status === "in_progress"}
                    <span class="glyph-live"></span>
                  {:else if entry.status === "cancelled"}
                    <span class="glyph-cancel">-</span>
                  {:else}
                    <span class="glyph-pending"></span>
                  {/if}
                </span>
                <span class="todo-text">{entry.content}</span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>
  </aside>
{/if}

<style>
  .todo-dock {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin-inline: auto;
    padding: 8px 28px 2px;
  }

  .tracking {
    container-type: inline-size;
    padding-block: 4px 0;
  }

  @media (max-width: 1220px) {
    .tracking {
      padding-inline: 22px;
      max-width: calc(var(--content-w) + 44px);
    }
  }

  .todo-shell {
    border-radius: calc(10px * var(--round));
    background: var(--surface);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.045),
      0 0 0 1px var(--line);
  }

  .todo-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 34px;
    padding: 5px 11px;
    border-radius: calc(10px * var(--round));
    color: var(--text-2);
    font-size: 12.5px;
    text-align: left;
    transition: background 150ms var(--ease), color 150ms var(--ease);
  }

  .todo-bar:hover {
    background: color-mix(in srgb, var(--text) 3.5%, transparent);
    color: var(--text);
  }

  .todo-bar:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .todo-ring {
    display: grid;
    place-items: center;
    flex: none;
  }

  .todo-ring svg {
    transform: rotate(-90deg);
  }

  .ring-track {
    fill: none;
    stroke: var(--line-strong);
    stroke-width: 1.8;
  }

  .ring-fill {
    fill: none;
    stroke: var(--primary);
    stroke-width: 1.8;
    stroke-linecap: round;
    transition: stroke-dashoffset 220ms var(--ease);
  }

  .ring-fill.is-done {
    stroke: var(--success);
  }

  .todo-count {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .todo-headline {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-body);
    font-weight: 450;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .todo-headline.is-done {
    color: var(--muted);
  }

  .todo-chevron {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--muted);
    transition: transform 180ms var(--ease);
  }

  .todo-chevron.is-open {
    transform: rotate(90deg);
  }

  .todo-body {
    min-width: 0;
  }

  .todo-list {
    display: grid;
    gap: 2px;
    max-height: 210px;
    margin: 0;
    padding: 4px 11px 10px;
    overflow-y: auto;
    overscroll-behavior: contain;
    border-top: 1px solid var(--line);
    list-style: none;
  }

  .todo-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 3px 2px;
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .todo-row.is-active {
    color: var(--text);
    font-weight: 500;
  }

  .todo-row.is-done {
    color: var(--muted);
  }

  .todo-row.is-done .todo-text {
    text-decoration: line-through;
    text-decoration-color: color-mix(in srgb, var(--text) 22%, transparent);
  }

  .todo-glyph {
    display: grid;
    place-items: center;
    width: 16px;
    height: 18px;
    flex: none;
  }

  .glyph-check {
    display: grid;
    place-items: center;
    color: var(--success);
  }

  .glyph-live {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--primary);
  }

  .glyph-pending {
    width: 8px;
    height: 8px;
    border: 1.4px solid var(--muted);
    border-radius: 50%;
    opacity: 0.7;
  }

  .glyph-cancel {
    color: var(--muted);
    font-size: 12px;
  }

  .todo-text {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
