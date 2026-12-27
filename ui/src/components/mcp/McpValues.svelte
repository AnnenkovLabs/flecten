<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { ValueRow } from "../../lib/mcp/app-values";

  /** `clamp` closes a list past six lines. */
  let { rows, clamp = false }: { rows: ValueRow[]; clamp?: boolean } = $props();
  let open = $state(false);
  let long = $state(false);
  const uid = $props.id();

  function measure(node: HTMLElement) {
    const check = () => {
      if (!open) long = node.scrollHeight > node.clientHeight + 1;
    };
    const observer = new ResizeObserver(check);
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }
</script>

<div class="values" class:is-closed={clamp && !open} class:is-long={long} id={uid} use:measure>
  <dl>
    {#each rows as row (row.label)}
      <div class="row" class:is-block={row.block}>
        <dt>{row.label}</dt>
        <dd>{row.text}</dd>
      </div>
    {/each}
  </dl>
</div>
{#if clamp && (long || open)}
  <button class="more" type="button" aria-expanded={open} aria-controls={uid} onclick={() => (open = !open)}>
    {open ? t("Show less") : t("Show all")}
  </button>
{/if}

<style>
  .values {
    min-width: 0;
    font-size: 12.5px;
    line-height: 18px;
  }

  .values.is-closed {
    max-height: calc(6 * 18px + 8px);
    overflow: hidden;
  }

  .values.is-closed.is-long {
    mask-image: linear-gradient(to bottom, #000 70%, transparent);
  }

  dl {
    display: grid;
    gap: 2px;
    margin: 0;
  }

  .row {
    display: flex;
    align-items: baseline;
    gap: 10px;
    min-width: 0;
  }

  .row.is-block {
    display: grid;
    gap: 3px;
    margin-bottom: 4px;
  }

  dt {
    flex: none;
    min-width: 72px;
    max-width: 40%;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  dd {
    min-width: 0;
    margin: 0;
    color: var(--text);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .is-block dt {
    max-width: none;
  }

  .is-block dd {
    padding: 6px 9px;
    border-radius: calc(7px * var(--round));
    background: rgba(0, 0, 0, 0.2);
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.2);
  }

  .more {
    justify-self: start;
    min-height: var(--control-sm-h);
    padding: 0 6px;
    margin-left: -6px;
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 12px;
  }

  .more:hover {
    background: color-mix(in srgb, var(--text) 5%, transparent);
    color: var(--text);
  }
</style>
