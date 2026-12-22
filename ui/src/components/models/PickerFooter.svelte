<script lang="ts">
  import { formatTokens } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import type { CacheWarning } from "../../lib/models/cache-warning";
  import type { ModelVariant } from "../../lib/types";

  interface Props {
    warning: CacheWarning | undefined;
    /** The pending choice is another model, not only another level or speed. */
    otherModel: boolean;
    keepLabel: string;
    onConfirm: () => void;
    onKeep: () => void;
    onCompact?: (() => void) | undefined;
    speeds: [string, ModelVariant][];
    speed: string | undefined;
    onSpeed: (speed: string | undefined) => void;
  }
  let { warning, otherModel, keepLabel, onConfirm, onKeep, onCompact, speeds, speed, onSpeed }: Props = $props();

  const options = $derived([
    { id: undefined, label: t("Standard") },
    ...speeds.map(([id, variant]) => ({ id, label: variant.name ?? id })),
  ]);
  const message = $derived.by(() => {
    if (!warning) return "";
    const tokens = formatTokens(warning.tokens);
    if (warning.cost === undefined) {
      return otherModel
        ? t("The new model will read the whole chat again: about {0} tokens.", [tokens])
        : t("The whole chat will be read again: about {0} tokens.", [tokens]);
    }
    const cost = `$${warning.cost.toFixed(2)}`;
    return otherModel
      ? t("The new model will read the whole chat again: about {0} tokens, about {1}.", [tokens, cost])
      : t("The whole chat will be read again: about {0} tokens, about {1}.", [tokens, cost]);
  });

  function move(event: KeyboardEvent): void {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const index = options.findIndex((option) => option.id === speed);
    const next = (Math.max(0, index) + step + options.length) % options.length;
    const group = event.currentTarget as HTMLElement;
    group.querySelectorAll<HTMLButtonElement>('[role="radio"]')[next]?.focus();
    onSpeed(options[next]?.id);
  }
</script>

{#if warning}
  <div class="picker-warning">
    <p role="alert">{message}</p>
    <div class="warning-actions">
      {#if warning.compact && onCompact}
        <button type="button" class="warning-button is-quiet" data-picker-focus onclick={onCompact}>{t("Compact first")}</button>
      {/if}
      <span class="warning-gap"></span>
      <button type="button" class="warning-button" data-picker-focus onclick={onKeep}>{t("Keep {0}", [keepLabel])}</button>
      <button type="button" class="warning-button is-primary" data-picker-focus onclick={onConfirm}>{t("Switch")}</button>
    </div>
  </div>
{:else if speeds.length > 0}
  <div class="picker-speed">
    <span class="speed-label">{t("Response speed")}</span>
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="segments" role="radiogroup" aria-label={t("Response speed")} onkeydown={move}>
      {#each options as option (option.id ?? "")}
        <button
          type="button"
          role="radio"
          aria-checked={option.id === speed}
          tabindex={option.id === speed ? 0 : -1}
          data-picker-focus={option.id === speed ? "" : undefined}
          onclick={() => onSpeed(option.id)}
        >{option.label}</button>
      {/each}
    </div>
  </div>
{/if}
