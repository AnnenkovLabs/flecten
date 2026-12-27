<script lang="ts">
  import type { ModelChoice } from "../../../../shared/model-choice";
  import { t } from "../../lib/i18n.svelte";
  import { entryOf, levelOf, levelsOf, pickLevel } from "../../lib/models/choice";
  import { REASONING_LABELS } from "../../lib/settings-utils";
  import type { ProviderInfo, ReasoningEffort } from "../../lib/types";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";
  import ModelPicker from "../ModelPicker.svelte";
  import SettingsRow from "./SettingsRow.svelte";

  interface Props {
    title: string;
    description?: string;
    providers: ProviderInfo[];
    choice: ModelChoice | undefined;
    fallback?: ModelChoice | undefined;
    reasoningDefault?: "model" | "none" | "low";
    inherit?: string;
    disabled?: boolean;
    onChange: (choice: ModelChoice | undefined) => void;
  }
  let {
    title,
    description = "",
    providers,
    choice,
    fallback,
    reasoningDefault = "model",
    inherit,
    disabled = false,
    onChange,
  }: Props = $props();
  const effective = $derived(choice ?? fallback);
  const models = $derived(providers.find((provider) => provider.id === effective?.provider)?.models ?? {});
  const model = $derived(models[effective?.model ?? ""]);
  /** Several ids that are levels of one model: here the level chooses the id. */
  const family = $derived(
    effective && model && entryOf(models, effective.model)?.family ? levelsOf(models, effective.model) : undefined,
  );
  const hasReasoning = $derived(
    !!family || (!!model && model.reasoning !== false && model.reasoningMode !== "none"),
  );
  const toggle = $derived(model?.reasoningMode === "toggle");
  const levels = $derived<ReasoningEffort[]>(
    family ? family.levels : toggle
      ? ["none", "medium"]
      : model?.reasoningLevels?.length
        ? model.reasoningLevels
        : ["low", "medium", "high"],
  );
  const variants = $derived(Object.entries(model?.variants ?? {}));
  const fixedReasoning = $derived(model?.variants?.[effective?.variant ?? ""]?.reasoning);

  function setReasoning(value: string): void {
    if (!effective) return;
    const next = { ...effective };
    if (family) {
      const picked = pickLevel(models, effective.model, (value || "auto") as ReasoningEffort | "auto");
      next.model = picked.model;
      value = picked.reasoning === "auto" ? "" : picked.reasoning;
    }
    if (value) next.reasoning = value as ReasoningEffort;
    else delete next.reasoning;
    onChange(next);
  }

  function setVariant(value: string): void {
    if (!choice) return;
    const next = { ...choice };
    if (value) next.variant = value;
    else delete next.variant;
    onChange(next);
  }
</script>

<SettingsRow {title} {description} stacked>
  <div class="model-default-stack" class:is-disabled={disabled}>
    <div class="model-default-controls" class:has-variant={Boolean(choice && variants.length)}>
      <div class="model-default-field model-default-field--model">
        <div class="model-default-field-head">
          <span class="model-default-label">{t("Model")}</span>
          {#if choice && inherit}
            <button
              class="model-default-reset"
              type="button"
              {disabled}
              onclick={() => onChange(undefined)}
            >
              <Icon name="refresh" size={11} />
              <span>{inherit}</span>
            </button>
          {/if}
        </div>
        <ModelPicker
          {providers}
          provider={choice?.provider ?? ""}
          model={choice?.model ?? ""}
          placeholder={inherit ?? t("Select a model")}
          ariaLabel={title}
          disabled={disabled || providers.length === 0}
          onSelect={(provider, model) => {
            if (choice && choice.provider === provider && choice.model === model) return;
            onChange({ provider, model });
          }}
        />
      </div>
      <div class="model-default-field">
        <div class="model-default-field-head">
          <span class="model-default-label">{t("Reasoning level")}</span>
        </div>
        <Select
          class="st-input"
          aria-label={`${title}: ${t("Model reasoning level")}`}
          disabled={disabled || !hasReasoning || !!fixedReasoning}
          value={hasReasoning
            ? (fixedReasoning ??
              (family && effective ? levelOf(models, effective.model, effective.reasoning ?? "auto").replace("auto", "") : (effective?.reasoning ?? "")))
            : ""}
          onchange={setReasoning}
          options={hasReasoning
            ? [
                ...(family && !family.auto
                  ? []
                  : [{
                      value: "",
                      label:
                        reasoningDefault === "none"
                          ? t("Default: no reasoning")
                          : reasoningDefault === "low"
                            ? t("Default: low")
                            : t("Model default"),
                    }]),
                ...(fixedReasoning && !levels.includes(fixedReasoning)
                  ? [{ value: fixedReasoning, label: REASONING_LABELS[fixedReasoning] ?? fixedReasoning }]
                  : []),
                ...levels.map((level) => ({
                  value: level,
                  label: toggle
                    ? level === "none"
                      ? t("Off")
                      : t("Enabled")
                    : (REASONING_LABELS[level] ?? level),
                })),
              ]
            : [
                {
                  value: "",
                  label: model ? t("Reasoning is not supported") : t("Select a model first"),
                },
              ]}
        />
      </div>
      {#if choice && variants.length}
        <div class="model-default-field">
          <div class="model-default-field-head">
            <span class="model-default-label">{t("Model variant")}</span>
          </div>
          <Select
            class="st-input"
            aria-label={`${title}: ${t("Model variant")}`}
            {disabled}
            value={choice.variant ?? ""}
            onchange={setVariant}
            options={[
              { value: "", label: t("Default variant") },
              ...variants.map(([id, variant]) => ({ value: id, label: variant.name ?? id })),
            ]}
          />
        </div>
      {/if}
    </div>
    {#if fixedReasoning}
      <p class="model-default-hint">{t("Reasoning is set by the model variant.")}</p>
    {/if}
    {#if !choice && fallback && hasReasoning}
      <p class="model-default-hint">
        {t("Changing reasoning selects the inherited model for this role.")}
      </p>
    {/if}
  </div>
</SettingsRow>

<style>
  .model-default-stack {
    container-type: inline-size;
    display: grid;
    gap: 8px;
    width: 100%;
    min-width: 0;
  }
  .model-default-stack.is-disabled .model-default-label { color: var(--text-2); }
  .model-default-controls {
    display: grid;
    grid-template-columns: minmax(220px, 1.35fr) minmax(180px, 1fr);
    align-items: start;
    gap: 12px;
    width: 100%;
    min-width: 0;
    margin-top: 2px;
  }
  .model-default-controls.has-variant {
    grid-template-columns: minmax(220px, 1.35fr) minmax(160px, 1fr) minmax(150px, 0.95fr);
  }
  .model-default-field {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
  .model-default-field-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 24px;
    min-width: 0;
  }
  .model-default-label {
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .model-default-hint {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
    text-wrap: pretty;
  }
  .model-default-controls :global(.model-picker) {
    width: 100%;
    min-width: 0;
  }
  .model-default-controls :global(.model-picker .model-button) {
    justify-content: space-between;
    width: 100%;
    max-width: 100%;
    height: var(--control-h);
    padding: 0 11px;
    border-radius: calc(8px * var(--round));
    background: var(--bg);
    color: var(--text);
    font-size: 13px;
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }
  .model-default-controls :global(.model-picker .model-button.is-placeholder) {
    color: var(--text-2);
  }
  .model-default-controls :global(.model-picker .model-button:hover:not(:disabled)) {
    background: var(--raised);
  }
  .model-default-controls :global(.model-picker .model-button:disabled) {
    opacity: 1;
    background: transparent;
    color: var(--muted);
    cursor: default;
  }
  .model-default-controls :global(.st-input) {
    width: 100%;
    max-width: 100%;
    height: var(--control-h);
    min-height: var(--control-h);
  }
  .model-default-controls :global(.custom-select.st-input:disabled) {
    height: auto;
    padding-block: 5px;
    background: transparent;
    color: var(--muted);
    opacity: 1;
  }
  .model-default-controls :global(.custom-select:disabled .custom-select-value) {
    white-space: normal;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .model-default-controls :global(.custom-select:disabled .custom-select-caret) { display: none; }
  .model-default-reset {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    min-height: 24px;
    padding: 2px 6px;
    margin-right: -6px;
    border-radius: calc(5px * var(--round));
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }
  .model-default-reset span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .model-default-reset:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text) 6%, transparent);
    color: var(--text);
  }
  .model-default-reset:disabled {
    opacity: 0.45;
  }
  @container (max-width: 565px) {
    .model-default-controls,
    .model-default-controls.has-variant {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
