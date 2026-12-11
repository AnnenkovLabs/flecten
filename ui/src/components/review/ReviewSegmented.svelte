<script lang="ts" generics="T extends string">
  import { tick } from "svelte";

  interface Option {
    value: T;
    label: string;
    hint?: string | undefined;
    /** Signal bars from 1 to 3, for a control that sets an amount. */
    bars?: number | undefined;
  }

  interface Props {
    label: string;
    options: readonly Option[];
    value: T;
    onChange: (next: T) => void;
  }

  let { label, options, value, onChange }: Props = $props();

  let group = $state<HTMLDivElement | null>(null);
  const index = $derived(Math.max(0, options.findIndex((option) => option.value === value)));

  async function step(event: KeyboardEvent): Promise<void> {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const delta = event.key === "ArrowRight" ? 1 : -1;
    const next = options[Math.max(0, Math.min(options.length - 1, index + delta))];
    if (!next || next.value === value) return;
    onChange(next.value);
    await tick();
    group?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
  }
</script>

<!-- One sliding thumb over the stops, the same tactile control as the Kanban priority. -->
<div
  bind:this={group}
  class="rv-segmented"
  role="radiogroup"
  aria-label={label}
  style={`--count: ${Math.max(1, options.length)}; --idx: ${index}`}
>
  <span class="rv-segmented-thumb" aria-hidden="true"></span>
  {#each options as option (option.value)}
    {@const active = option.value === value}
    <button
      type="button"
      class="rv-segmented-stop"
      class:is-active={active}
      role="radio"
      aria-checked={active}
      tabindex={active ? 0 : -1}
      data-tooltip={option.hint}
      onclick={() => onChange(option.value)}
      onkeydown={(event) => void step(event)}
    >
      {#if option.bars}
        <span class="rv-bars" aria-hidden="true">
          {#each [1, 2, 3] as bar (bar)}
            <i class:is-lit={bar <= (option.bars ?? 0)}></i>
          {/each}
        </span>
      {/if}
      <span class="rv-segmented-label">{option.label}</span>
    </button>
  {/each}
</div>
