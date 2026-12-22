<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { LevelSet } from "../../lib/models/choice";
  import { REASONING_LABELS } from "../../lib/settings-utils";
  import type { ReasoningChoice } from "../../lib/types";
  import EffortGlyph from "./EffortGlyph.svelte";

  interface Props {
    set: LevelSet;
    level: ReasoningChoice;
    /** The chosen speed fixes the level. */
    fixed?: ReasoningChoice | undefined;
    onChoose: (level: ReasoningChoice) => void;
  }
  let { set, level, fixed, onChoose }: Props = $props();

  const options = $derived<{ value: ReasoningChoice; label: string }[]>(
    set.toggle
      ? [{ value: "auto", label: t("On") }, { value: "none", label: t("Off") }]
      : [
          ...(set.auto ? [{ value: "auto" as const, label: t("auto") }] : []),
          ...set.levels.map((value) => ({ value, label: REASONING_LABELS[value] ?? value })),
        ],
  );
  const checked = $derived(fixed ?? level);
  const focusable = $derived(
    options.some((option) => option.value === checked) ? checked : options[0]?.value,
  );
  let group = $state<HTMLDivElement>();

  function move(event: KeyboardEvent): void {
    const radios = [...(group?.querySelectorAll<HTMLButtonElement>('[role="radio"]') ?? [])];
    const index = radios.indexOf(document.activeElement as HTMLButtonElement);
    const next = {
      ArrowDown: (index + 1) % radios.length,
      ArrowUp: (index - 1 + radios.length) % radios.length,
      Home: 0,
      End: radios.length - 1,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    radios[next]?.focus();
    const option = options[next];
    if (option) onChoose(option.value);
  }
</script>

<div class="level-column">
  <p class="level-title">{t("Reasoning")}</p>
  {#if set.levels.length === 0}
    <p class="level-empty">{t("This model has no reasoning levels")}</p>
  {:else}
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="level-list" role="radiogroup" aria-label={t("Model reasoning level")} bind:this={group} onkeydown={move}>
      {#each options as option (option.value)}
        <button
          type="button"
          class="level"
          class:is-auto={option.value === "auto" && !set.toggle}
          role="radio"
          aria-checked={option.value === checked}
          tabindex={option.value === focusable ? 0 : -1}
          data-picker-focus={option.value === focusable ? "" : undefined}
          disabled={fixed !== undefined}
          onclick={() => onChoose(option.value)}
        >
          <span class="level-mark" aria-hidden="true"></span>
          <EffortGlyph level={option.value} />
          <span class="level-name">{option.label}</span>
        </button>
      {/each}
    </div>
    {#if fixed !== undefined}
      <p class="level-empty">{t("Reasoning is set by the model variant.")}</p>
    {/if}
  {/if}
</div>
