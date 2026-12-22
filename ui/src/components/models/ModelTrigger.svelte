<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { themeState } from "../../lib/theme.svelte";
  import type { ModelVariant, ProviderInfo, ReasoningChoice } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ModelGlyph from "../ModelGlyph.svelte";
  import PrismIcon from "../themes/PrismIcon.svelte";
  import EffortGlyph from "./EffortGlyph.svelte";

  interface Props {
    label: string;
    model: string;
    provider: ProviderInfo | undefined;
    level: { value: ReasoningChoice; text: string } | undefined;
    speed: ModelVariant | undefined;
    speedId: string | undefined;
    open: boolean;
    disabled: boolean;
    ariaLabel: string | undefined;
    onclick: () => void;
    element?: HTMLButtonElement | null;
  }
  let {
    label, model, provider, level, speed, speedId, open, disabled, ariaLabel, onclick,
    element = $bindable(),
  }: Props = $props();

  const info = $derived(provider?.models[model]);
  const selected = $derived(Boolean(model && (info || provider)));
  const speedName = $derived(speed ? (speed.name ?? speedId) : undefined);
</script>

<button
  class="model-button"
  type="button"
  class:is-open={open}
  class:is-placeholder={!selected}
  aria-label={ariaLabel}
  aria-haspopup="dialog"
  aria-expanded={open}
  data-tooltip={selected
    ? [provider?.name ?? t("Provider"), model, level?.text, speedName].filter(Boolean).join(" · ")
    : undefined}
  {disabled}
  bind:this={element}
  {onclick}
>
  <span class="model-trigger-main">
    {#if selected}
      <span class="model-trigger-glyph" aria-hidden="true">
        <ModelGlyph modelId={model} model={info} {provider} size={14} />
      </span>
    {:else if themeState.current === "obsidian-prism"}
      <span class="prism-model-spark" aria-hidden="true">
        <PrismIcon name="spark" size={14} colorSpark />
      </span>
    {/if}
    <span class="model-name">{label}</span>
    {#if level}
      <span class="trigger-level">{level.text}</span>
      <span class="trigger-level-glyph"><EffortGlyph level={level.value} /></span>
    {/if}
    {#if speed}
      <span class="trigger-speed" aria-label={speedName}><Icon name="flash" size={12} /></span>
    {/if}
  </span>
  <span class="chevron"><Icon name="chevron-down" size={11} /></span>
</button>
