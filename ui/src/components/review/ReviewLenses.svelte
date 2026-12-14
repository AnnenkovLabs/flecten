<script lang="ts">
  import { tick } from "svelte";
  import { BUILTIN_LENSES } from "../../../../shared/review";
  import { t } from "../../lib/i18n.svelte";
  import { lensHint, lensLabel } from "../../lib/review/labels";
  import { PRIMARY_LENSES } from "../../lib/review/setup";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const form = $derived(review.form);
  let adding = $state(false);
  let add = $state<HTMLButtonElement | null>(null);
  let nameField = $state<HTMLInputElement | null>(null);

  async function editLens(open: boolean): Promise<void> {
    adding = open;
    await tick();
    if (adding) nameField?.focus();
    else add?.focus();
  }
  let expanded = $state(false);
  let title = $state("");
  let instructions = $state("");

  /** The everyday lenses and every lens that is on. The rest wait behind one key. */
  const shown = $derived(
    BUILTIN_LENSES.filter(
      (lens) => expanded || PRIMARY_LENSES.includes(lens) || form.selectedLenses.includes(lens),
    ),
  );
  const hidden = $derived(BUILTIN_LENSES.length - shown.length);
  /** Lenses the agent proposed that the user has not saved yet. */
  const suggested = $derived(
    (review.suggestions?.lenses ?? []).filter(
      (lens) => !form.customLenses.some((own) => own.title.toLowerCase() === lens.title.toLowerCase()),
    ),
  );

  function cancelOnEscape(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    void editLens(false);
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!form.saveCustomLens(title, instructions)) return;
    void editLens(false);
    title = "";
    instructions = "";
  }
</script>

<!-- A switchboard: every key has its own light, so what is on reads at a glance. -->
<div class="review-board" role="group" aria-label={t("What to look for")}>
  {#each shown as lens (lens)}
    {@const on = form.selectedLenses.includes(lens)}
    <button
      type="button"
      class="review-key"
      class:is-on={on}
      aria-pressed={on}
      data-tooltip={lensHint(lens)}
      onclick={() => form.toggleLens(lens)}
    >
      <span class="review-key-led" aria-hidden="true"></span>
      {lensLabel(lens)}
    </button>
  {/each}

  {#each form.customLenses as lens (lens.id)}
    {@const on = form.selectedCustomIds.includes(lens.id)}
    <span class="review-own-lens">
      <button
        type="button"
        class="review-key"
        class:is-on={on}
        aria-pressed={on}
        data-tooltip={lens.instructions.slice(0, 160)}
        onclick={() => form.toggleCustomLens(lens.id)}
      >
        <span class="review-key-led" aria-hidden="true"></span>
        {lens.title}
      </button>
      <button
        type="button"
        class="review-key-side"
        aria-label={t("Delete lens")}
        data-tooltip={t("Delete lens")}
        onclick={() => form.removeCustomLens(lens.id)}
      >
        <Icon name="x" size={11} />
      </button>
    </span>
  {/each}

  {#each suggested as lens, index (index)}
    {@const on = form.isSuggestedPicked(lens.title)}
    <span class="review-suggested-lens">
      <button
        type="button"
        class="review-key is-suggested"
        class:is-on={on}
        aria-pressed={on}
        data-tooltip={lens.instructions.slice(0, 240)}
        onclick={() => form.toggleSuggested(lens)}
      >
        <Icon name="spark" size={12} />
        {lens.title}
      </button>
      <button
        type="button"
        class="review-key-side"
        aria-label={t("Save lens")}
        data-tooltip={t("Saved lenses stay available in every project.")}
        onclick={() => form.pinSuggested(lens)}
      >
        <Icon name="plus" size={11} />
      </button>
    </span>
  {/each}

  {#if review.generating && suggested.length === 0}
    <span class="review-key-skeleton" aria-hidden="true"></span>
    <span class="review-key-skeleton is-short" aria-hidden="true"></span>
  {/if}

  {#if hidden > 0}
    <button
      type="button"
      class="review-key is-quiet"
      aria-label={t("More checks")}
      data-tooltip={t("More checks")}
      onclick={() => (expanded = true)}
    >
      <Icon name="more" size={13} />
      {hidden}
    </button>
  {/if}

  {#if !adding}
    <button bind:this={add} type="button" class="review-key is-quiet" onclick={() => void editLens(true)}>
      <Icon name="plus" size={12} />
      {t("Add lens")}
    </button>
  {/if}
</div>

{#if adding}
  <form class="review-lens-form" onsubmit={submit}>
    <input
      bind:this={nameField}
      onkeydown={cancelOnEscape}
      class="st-input"
      type="text"
      maxlength="80"
      placeholder={t("Lens name")}
      aria-label={t("Lens name")}
      bind:value={title}
    />
    <textarea
      class="st-textarea"
      onkeydown={cancelOnEscape}
      rows="3"
      maxlength="4000"
      placeholder={t("What the reviewer should look for")}
      aria-label={t("What the reviewer should look for")}
      bind:value={instructions}
    ></textarea>
    <div class="review-row">
      <button
        type="submit"
        onkeydown={cancelOnEscape}
        class="st-btn st-btn--primary st-btn--sm"
        disabled={!title.trim() || !instructions.trim()}
      >
        {t("Save lens")}
      </button>
      <button type="button" class="st-btn st-btn--quiet st-btn--sm" onkeydown={cancelOnEscape} onclick={() => void editLens(false)}>
        {t("Cancel")}
      </button>
    </div>
    <span class="st-hint">{t("Saved lenses stay available in every project.")}</span>
  </form>
{/if}
