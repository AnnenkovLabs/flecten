<script lang="ts">
  import { BUILTIN_LENSES } from "../../../../shared/review";
  import { t } from "../../lib/i18n.svelte";
  import { lensHint, lensLabel } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const form = $derived(review.form);
  let adding = $state(false);
  let title = $state("");
  let instructions = $state("");

  /** Lenses the agent proposed that the user has not saved yet. */
  const suggested = $derived(
    (review.suggestions?.lenses ?? []).filter(
      (lens) => !form.customLenses.some((own) => own.title.toLowerCase() === lens.title.toLowerCase()),
    ),
  );

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!form.saveCustomLens(title, instructions)) return;
    adding = false;
    title = "";
    instructions = "";
  }
</script>

<section class="review-section">
  <h3 class="review-section-title">{t("Review lenses")}</h3>
  <div class="review-chips">
    {#each BUILTIN_LENSES as lens (lens)}
      <button
        type="button"
        class="st-chip"
        class:is-on={form.selectedLenses.includes(lens)}
        aria-pressed={form.selectedLenses.includes(lens)}
        data-tooltip={lensHint(lens)}
        onclick={() => form.toggleLens(lens)}
      >
        {lensLabel(lens)}
      </button>
    {/each}
    {#each form.customLenses as lens (lens.id)}
      <span class="review-own-lens">
        <button
          type="button"
          class="st-chip"
          class:is-on={form.selectedCustomIds.includes(lens.id)}
          aria-pressed={form.selectedCustomIds.includes(lens.id)}
          data-tooltip={lens.instructions.slice(0, 160)}
          onclick={() => form.toggleCustomLens(lens.id)}
        >
          {lens.title}
        </button>
        <button
          type="button"
          class="review-chip-remove"
          aria-label={t("Delete lens")}
          data-tooltip={t("Delete lens")}
          onclick={() => form.removeCustomLens(lens.id)}
        >
          <Icon name="x" size={11} />
        </button>
      </span>
    {/each}
    {#if !adding}
      <button type="button" class="st-chip" onclick={() => (adding = true)}>
        <Icon name="plus" size={12} />
        {t("Add lens")}
      </button>
    {/if}
  </div>

  {#if adding}
    <form class="review-lens-form" onsubmit={submit}>
      <input
        class="st-input"
        type="text"
        maxlength="80"
        placeholder={t("Lens name")}
        aria-label={t("Lens name")}
        bind:value={title}
      />
      <textarea
        class="st-textarea"
        rows="3"
        maxlength="4000"
        placeholder={t("What the reviewer should look for")}
        aria-label={t("What the reviewer should look for")}
        bind:value={instructions}
      ></textarea>
      <div class="review-row">
        <button
          type="submit"
          class="st-btn st-btn--primary st-btn--sm"
          disabled={!title.trim() || !instructions.trim()}
        >
          {t("Save lens")}
        </button>
        <button type="button" class="st-btn st-btn--quiet st-btn--sm" onclick={() => (adding = false)}>
          {t("Cancel")}
        </button>
      </div>
      <span class="st-hint">{t("Saved lenses stay available in every project.")}</span>
    </form>
  {/if}

  {#if suggested.length > 0}
    <h4 class="review-subtitle">{t("Suggested lenses")}</h4>
    <div class="review-list">
      {#each suggested as lens, index (index)}
        <div class="review-suggested-lens">
          <span class="review-choice-main">
            <span class="review-choice-title">{lens.title}</span>
            <span class="review-choice-detail">{lens.instructions}</span>
          </span>
          <button
            type="button"
            class="st-btn st-btn--quiet st-btn--sm"
            onclick={() => form.saveCustomLens(lens.title, lens.instructions)}
          >
            {t("Save lens")}
          </button>
        </div>
      {/each}
    </div>
  {/if}
</section>
