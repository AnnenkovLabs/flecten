<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { expandable } from "../lib/motion";
  import type { ActionGroup } from "../lib/run/action-groups";
  import type { RunSearchFocus } from "../lib/thread-search";
  import Icon from "./Icon.svelte";
  import RunActionRow from "./RunActionRow.svelte";

  let { group, searchFocus }: { group: ActionGroup; searchFocus?: RunSearchFocus | undefined } = $props();
  let expanded = $state(false);
  let wasFailed = false;

  const uid = $props.id();
  const listId = `action-group-${uid}`;

  $effect(() => {
    // A failed call inside must not hide behind a closed group.
    if (group.failed && !wasFailed) expanded = true;
    wasFailed = group.failed;
  });
  $effect(() => {
    if (searchFocus?.groupId === group.id) expanded = true;
  });
</script>

<div class="group" class:is-failed={group.failed}>
  <button
    class="group-line"
    type="button"
    aria-expanded={expanded}
    aria-controls={listId}
    data-tooltip={expanded ? t("Collapse calls") : t("Show each call")}
    onclick={() => (expanded = !expanded)}
  >
    <span class="group-icon" aria-hidden="true">
      <Icon name="search" size={14} />
    </span>
    <span class="group-label">{group.label}</span>
    <span class="group-trail">
      {#if group.duration}
        <span class="group-time">{group.duration}</span>
      {/if}
      <span class="chevron" class:is-open={expanded}>
        <Icon name="chevron-right" size={12} />
      </span>
    </span>
  </button>

  <div class="group-list" id={listId} use:expandable={expanded}>
    {#each group.actions as action (action.id)}
      <RunActionRow
        {action}
        searchFocus={searchFocus?.actionId === action.id ? searchFocus : undefined}
      />
    {/each}
  </div>
</div>

<style>
  .group {
    min-width: 0;
  }

  .group-line {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 2px 6px;
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.4;
    text-align: left;
    transition: background 150ms var(--ease);
  }

  .group-line:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
  }

  .group-line:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .group-icon {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--muted);
  }

  .group.is-failed .group-icon,
  .group.is-failed .group-label {
    color: var(--warning);
  }

  .group-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-weight: 450;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .group-trail {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex: none;
    margin-left: auto;
  }

  .group-time {
    min-width: 36px;
    color: var(--muted);
    font-size: 12px;
    text-align: right;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .chevron {
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    flex: none;
    color: var(--muted);
    opacity: 0.6;
    transition:
      transform 180ms var(--ease),
      opacity 150ms var(--ease);
  }

  .group-line:hover .chevron {
    opacity: 1;
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  .group-list {
    display: grid;
    gap: 1px;
    min-width: 0;
    margin: 1px 0 2px 13px;
    padding-left: 10px;
    border-left: 1px solid var(--line);
  }
</style>
