<script lang="ts" generics="T extends string">
  import { navigateRadio } from "./radio-navigation";

  interface Option {
    value: T;
    label: string;
    hint?: string | undefined;
  }

  interface Props {
    label: string;
    options: readonly Option[];
    value: T;
    onChange: (next: T) => void;
  }

  let { label, options, value, onChange }: Props = $props();

  const uid = $props.id();
  const index = $derived(Math.max(0, options.findIndex((option) => option.value === value)));

</script>

<!-- One sliding thumb over the stops, the same tactile control as the Kanban priority. -->
<div
  class="rv-segmented"
  role="radiogroup"
  aria-label={label}
  style={`--count: ${Math.max(1, options.length)}; --idx: ${index}`}
>
  <span class="rv-segmented-thumb" aria-hidden="true"></span>
  {#each options as option, number (option.value)}
    {@const active = option.value === value}
    <button
      type="button"
      class="rv-segmented-stop"
      class:is-active={active}
      role="radio"
      aria-checked={active}
      tabindex={active ? 0 : -1}
      aria-describedby={option.hint ? `${uid}-help-${number}` : undefined}
      onclick={() => onChange(option.value)}
      onkeydown={navigateRadio}
    >
      <span class="rv-segmented-label">{option.label}</span>
      {#if option.hint}<span id={`${uid}-help-${number}`} hidden>{option.hint}</span>{/if}
    </button>
  {/each}
</div>
