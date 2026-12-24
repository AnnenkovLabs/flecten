<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { Structured } from "../../lib/mcp/app-values";
  import McpValues from "./McpValues.svelte";

  let { view }: { view: Structured } = $props();
</script>

{#if view.kind === "rows"}
  <div class="scroll"><McpValues rows={view.rows} /></div>
{:else}
  <div class="scroll table">
    <table>
      {#if view.title}<caption>{view.title}</caption>{/if}
      <thead>
        <tr>{#each view.columns as column (column)}<th scope="col">{column}</th>{/each}</tr>
      </thead>
      <tbody>
        {#each view.rows as row, index (index)}
          <tr>{#each row as cell, column (column)}<td>{cell}</td>{/each}</tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if view.more > 0}<p class="rest">{t("and {0} more", [view.more])}</p>{/if}
{/if}

<style>
  .scroll {
    max-height: 240px;
    overflow: auto;
    overscroll-behavior: contain;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    text-align: left;
  }

  caption {
    padding-bottom: 4px;
    color: var(--muted);
    font-size: 11.5px;
    text-align: left;
  }

  th,
  td {
    max-width: 320px;
    padding: 4px 14px 4px 0;
    border-bottom: 1px solid var(--line);
    vertical-align: top;
    text-align: left;
    overflow-wrap: anywhere;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--bg);
    color: var(--muted);
    font-weight: 500;
    white-space: nowrap;
  }

  td {
    color: var(--text-2);
  }

  .rest {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }
</style>
