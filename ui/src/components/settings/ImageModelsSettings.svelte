<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { MAX_IMAGE_MODELS, moveImageModel } from "../../lib/settings/images";
  import type { HarnessSettings } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ImageModelComposer from "./ImageModelComposer.svelte";
  import ImageModelRow from "./ImageModelRow.svelte";

  let { config }: { config: HarnessSettings } = $props();
  let adding = $state(false);
  let card = $state<HTMLDivElement>();

  const models = $derived(config.images?.models ?? []);

  function placeholder(position: number): string {
    if (position === 0) return t("Everyday pictures, photos and illustrations");
    if (position === 1) return t("Posters and anything with text inside the picture");
    if (position === 2) return t("Quick drafts and variants");
    return t("When the agent should pick this model");
  }

  async function focus(selector: string): Promise<void> {
    await tick();
    card?.querySelector<HTMLElement>(selector)?.focus();
  }

  function move(id: string, index: number, delta: -1 | 1): void {
    const list = config.images?.models;
    if (!list?.[index + delta]) return;
    moveImageModel(list, index, delta);
    // Moving the row in the page drops focus from its button.
    void focus(`[data-model="${id}"] [data-move="${delta}"]`);
  }

  function remove(index: number): void {
    config.images?.models.splice(index, 1);
    const next = config.images?.models[Math.min(index, models.length - 1)];
    void focus(next ? `[data-model="${next.id}"] [data-remove]` : "[data-add]");
  }

  function done(): void {
    adding = false;
    void focus("[data-add]");
  }
</script>

<div class="st-group image-settings">
  <h3 class="st-group-title">{t("Image generation")}</h3>
  <div class="st-card" bind:this={card}>
    {#each models as model, index (model.id)}
      <ImageModelRow {config} {model} {index} total={models.length} placeholder={placeholder(index)}
        onMove={(delta) => move(model.id, index, delta)} onRemove={() => remove(index)} />
    {/each}
    {#if adding}
      <ImageModelComposer {config} placeholder={placeholder(models.length)} onDone={done} />
    {:else if models.length === 0}
      <div class="st-empty-row">
        <span>{t("Add a model and the agent can create and edit pictures.")}</span>
        <button class="st-btn" type="button" data-add onclick={() => (adding = true)}>{t("Add model")}</button>
      </div>
    {:else if models.length < MAX_IMAGE_MODELS}
      <div class="st-row">
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" data-add onclick={() => (adding = true)}>
          <Icon name="plus" size={13} />{t("Add model")}
        </button>
      </div>
    {/if}
  </div>
</div>
