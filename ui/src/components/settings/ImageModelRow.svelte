<script lang="ts">
  import { type ImageModelConfig, imageSecretKey } from "../../../../shared/image-generation";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { ensureImages, imageServiceGap, imageServiceLabel } from "../../lib/settings/images";
  import type { HarnessSettings } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ImageServiceFields from "./ImageServiceFields.svelte";

  interface Props {
    config: HarnessSettings;
    model: ImageModelConfig;
    index: number;
    total: number;
    placeholder: string;
    onMove: (delta: -1 | 1) => void;
    onRemove: () => void;
  }
  let { config, model, index, total, placeholder, onMove, onRemove }: Props = $props();
  let open = $state(false);

  const entry = $derived(config.images?.services[model.service]);
  const gap = $derived(
    imageServiceGap(model.service, entry, {
      providers: config.providers,
      saved: settings.baseline?.images?.services[model.service],
      info: settings.info?.images?.find((service) => service.id === model.service),
      cleared: settings.clearApiKeys.includes(imageSecretKey(model.service)),
    }),
  );
</script>

<div class="model" role="group" aria-label={model.model} data-model={model.id}>
  <div class="head">
    <div class="title">
      <span class="st-row-title name">{model.model}</span>
      <span>{imageServiceLabel(model.service, entry)}</span>
      {#if index === 0}<span>{t("Default")}</span>{/if}
    </div>
    <div class="actions">
      {#if total > 1}
        <button class="st-icon-btn" type="button" data-move="-1" aria-label={t("Move up")}
          aria-disabled={index === 0} onclick={() => onMove(-1)}>
          <Icon name="arrow-up" size={15} />
        </button>
        <button class="st-icon-btn down" type="button" data-move="1" aria-label={t("Move down")}
          aria-disabled={index === total - 1} onclick={() => onMove(1)}>
          <Icon name="arrow-up" size={15} />
        </button>
      {/if}
      <button class="st-icon-btn" type="button" data-remove aria-label={t("Remove")} onclick={onRemove}>
        <Icon name="x" size={15} />
      </button>
    </div>
  </div>

  <label class="note">
    <span class="note-label">{t("When to use")}</span>
    <textarea class="st-input when" rows="1" maxlength="2000" {placeholder} value={model.useWhen}
      oninput={(event) => (model.useWhen = event.currentTarget.value)}></textarea>
  </label>

  <div class="connect">
    {#if gap}
      <span>{gap === "address" ? t("Needs an address") : t("Needs an API key")}</span>
    {/if}
    <button class="st-btn st-btn--quiet st-btn--sm" class:plain={!gap} type="button" aria-expanded={open}
      onclick={() => (open = !open)}>
      {gap ? t("Connect") : t("Connection")}
      {#if !gap}<Icon name="chevron-down" size={13} class={open ? "connect-open" : ""} />{/if}
    </button>
  </div>

  {#if open}
    <ImageServiceFields id={model.service} entry={entry ?? { headers: {} }} {config}
      mutate={(fn) => {
        const services = ensureImages(config).services;
        services[model.service] ??= { headers: {} };
        const target = services[model.service];
        if (target) fn(target);
      }} />
  {/if}
</div>

<style>
  .model { display: flex; flex-direction: column; gap: 6px; padding: 8px 12px 10px; }
  .head { display: flex; align-items: center; gap: 12px; }
  .title { display: flex; flex: 1; flex-wrap: wrap; align-items: baseline; column-gap: 10px; min-width: 0; color: var(--muted); font-size: 12px; }
  .name { overflow-wrap: anywhere; }
  .actions { display: flex; flex: none; gap: 4px; }
  .down :global(.icon) { rotate: 180deg; }
  .actions [aria-disabled="true"] { opacity: 0.35; cursor: default; }
  .note { display: flex; flex-direction: column; }
  .note-label { color: var(--muted); font-size: 12px; }
  /* A note at rest, the usual field on hover and focus. */
  .when { field-sizing: content; width: calc(100% + 20px); margin-inline: -10px; min-height: var(--control-h); max-height: calc(9em + 14px); padding: 6px 10px; line-height: 1.5; resize: none; }
  .when:not(:hover, :focus) { background: transparent; box-shadow: none; }
  .connect { display: flex; flex-wrap: wrap; align-items: center; column-gap: 4px; color: var(--muted); font-size: 12px; }
  .connect .plain { color: var(--muted); }
  .connect :global(.connect-open) { rotate: 180deg; }
</style>
