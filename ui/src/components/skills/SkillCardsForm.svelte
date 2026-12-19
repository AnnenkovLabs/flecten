<script lang="ts">
  import type { ModelChoice } from "../../../../shared/model-choice";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { REASONING_LABELS } from "../../lib/settings-utils";
  import { skillCards as cards } from "../../lib/skill-cards.svelte";
  import type { ProviderInfo, ReasoningChoice, ReasoningEffort } from "../../lib/types";
  import ComposerSelect from "../composer/ComposerSelect.svelte";
  import ModelPicker from "../ModelPicker.svelte";

  interface Props {
    providers: ProviderInfo[];
    /** The chat's current model, used until the user picks another one. */
    fallback: ModelChoice | undefined;
    /** Offers to write metadata again for skills that already have it. */
    rewrite?: boolean;
    onLater?: () => void;
  }
  let { providers, fallback, rewrite = false, onLater }: Props = $props();

  const usable = $derived(
    providers
      .map((entry) => ({
        ...entry,
        models: Object.fromEntries(Object.entries(entry.models).filter(([, model]) => !model.disabled)),
      }))
      .filter((entry) => Object.keys(entry.models).length > 0),
  );
  const modelOf = (choice: ModelChoice | undefined) =>
    choice ? usable.find((entry) => entry.id === choice.provider)?.models[choice.model] : undefined;
  const choice = $derived(
    [cards.choice, cards.snapshot?.model, fallback].find((entry) => modelOf(entry)),
  );
  const model = $derived(modelOf(choice));
  const variants = $derived(Object.entries(model?.variants ?? {}));
  const fixedReasoning = $derived(model?.variants?.[choice?.variant ?? ""]?.reasoning);
  const levels = $derived<ReasoningEffort[]>(
    model?.reasoningMode === "toggle"
      ? ["none"]
      : model?.reasoningLevels?.length
        ? model.reasoningLevels
        : ["low", "medium", "high"],
  );
  const hasReasoning = $derived(
    !!model && model.reasoning !== false && model.reasoningMode !== "none" && !fixedReasoning,
  );
  const snapshot = $derived(cards.snapshot);
  const missing = $derived(snapshot?.missing.length ?? 0);
  const tokens = $derived((snapshot?.usage.input ?? 0) + (snapshot?.usage.output ?? 0));

  function setReasoning(value: ReasoningChoice): void {
    if (!choice) return;
    const { reasoning: _, ...rest } = choice;
    cards.choice = value === "auto" ? rest : { ...rest, reasoning: value };
  }
  function setVariant(value: string): void {
    if (!choice) return;
    const { variant: _, ...rest } = choice;
    cards.choice = value ? { ...rest, variant: value } : rest;
  }
</script>

{#if snapshot && cards.writing}
  <div class="progress">
    <progress max={snapshot.progress.total} value={snapshot.progress.done + snapshot.failed.length}
      aria-label={t("Writing skill metadata")}></progress>
    <span role="status">{t("{0} of {1} skills", [snapshot.progress.done, snapshot.progress.total])}</span>
  </div>
  <div class="actions">
    <button class="st-btn st-btn--quiet" type="button" disabled={cards.busy} onclick={() => cards.cancel()}>{t("Cancel")}</button>
  </div>
{:else if snapshot && (missing > 0 || rewrite)}
  <div class="model" role="group" aria-label={t("Metadata model")}>
    <ModelPicker providers={usable} provider={choice?.provider ?? ""} model={choice?.model ?? ""}
      ariaLabel={t("Metadata model")} disabled={cards.busy || usable.length === 0}
      onSelect={(provider, next) => (cards.choice = { provider, model: next })} />
    {#if variants.length > 0}
      <ComposerSelect label={t("Model variant")} value={choice?.variant ?? ""} disabled={cards.busy}
        options={[{ value: "", label: t("Default variant") }, ...variants.map(([id, entry]) => ({ value: id, label: entry.name ?? id }))]}
        onChange={setVariant} />
    {/if}
    {#if hasReasoning}
      <ComposerSelect label={t("Model reasoning level")} value={choice?.reasoning ?? "auto"} disabled={cards.busy}
        options={[{ value: "auto" as ReasoningChoice, label: t("auto") }, ...levels.map((level) => ({ value: level as ReasoningChoice, label: REASONING_LABELS[level] ?? level }))]}
        onChange={setReasoning} />
    {/if}
  </div>
  <div class="actions">
    {#if onLater}
      <button class="st-btn st-btn--quiet" type="button" onclick={onLater}>{t("Not now")}</button>
    {/if}
    {#if missing > 0}
      <button class="st-btn st-btn--primary" type="button" disabled={!choice || cards.busy}
        onclick={() => choice && cards.write(choice)}>{t("Write metadata")}</button>
    {:else}
      <button class="st-btn" type="button" disabled={!choice || cards.busy}
        onclick={() => choice && cards.write(choice, true)}>{t("Write again")}</button>
    {/if}
  </div>
{/if}
{#if snapshot && !cards.writing}
  {#if tokens > 0}
    <p class="note">
      {t("Used {0} tokens", [tokens.toLocaleString(i18n.locale)])}{snapshot.usage.costUsd ? ` · $${snapshot.usage.costUsd.toFixed(3)}` : ""}
    </p>
  {/if}
  {#if snapshot.failed.length > 0}
    <details class="note">
      <summary>{t("Not written: {0}", [snapshot.failed.length])}</summary>
      {#each snapshot.failed as failure (failure.name)}<p>{failure.name}: {failure.message}</p>{/each}
    </details>
  {/if}
{/if}
{#if cards.error}<p class="st-error" role="alert">{cards.error}</p>{/if}

<style>
  .model { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; min-width: 0; }
  .model :global(.model-picker) { flex: 0 1 auto; min-width: 0; }
  .actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  .progress { display: grid; gap: 6px; color: var(--text-2); font-size: 12.5px; font-variant-numeric: tabular-nums; }
  progress { width: 100%; height: 4px; accent-color: var(--primary); }
  .note { margin: 0; color: var(--muted); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .note summary { cursor: pointer; }
  .note p { margin: 4px 0 0; }
</style>
