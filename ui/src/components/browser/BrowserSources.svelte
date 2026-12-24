<script lang="ts">
  import type { LoginSource } from "../../../../shared/browser";
  import { relativeTime } from "../../lib/ui-polish";
  import Icon from "../Icon.svelte";

  interface Props {
    sources: readonly LoginSource[];
    onPick: (source: LoginSource) => void;
  }

  let { sources, onPick }: Props = $props();
</script>

{#if sources.length}
  <ul>
    {#each sources as source (source.id)}
      <li>
        <button type="button" onclick={() => onPick(source)}>
          <Icon name="browser" size={15} />
          <span class="name">{source.browser}</span>
          <span class="profile">{source.profile}</span>
          {#if source.usedAt}<span class="used">{relativeTime(new Date(source.usedAt).toISOString())}</span>{/if}
          <Icon name="chevron-right" size={13} />
        </button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: min(240px, 34vh);
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: max(32px, var(--control-h));
    padding: 0 10px;
    border-radius: calc(7px * var(--round));
    background: var(--surface);
    color: var(--text-2);
    font-size: 13px;
    text-align: start;
    transition: background var(--t-touch) var(--ease);
  }

  button:hover {
    background: var(--raised-hover);
  }

  .name {
    color: var(--text);
    font-weight: 500;
    white-space: nowrap;
  }

  .profile {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .used {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
</style>
