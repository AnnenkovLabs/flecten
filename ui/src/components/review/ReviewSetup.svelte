<script lang="ts">
  import { REVIEW_MAX_MODELS, REVIEW_MODES } from "../../../../shared/review";
  import { t } from "../../lib/i18n.svelte";
  import { modeHint, modeLabel, startIssueLabel } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import type { ProviderInfo } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ModelPicker from "../ModelPicker.svelte";
  import ReviewLenses from "./ReviewLenses.svelte";
  import ReviewTargets from "./ReviewTargets.svelte";

  interface Props {
    review: ReviewStore;
    providers: ProviderInfo[];
  }

  let { review, providers }: Props = $props();

  const form = $derived(review.form);
  const issue = $derived(review.startIssue);
  const presetIssue = $derived(
    review.overview?.presets.find((preset) => preset.kind === form.choice)?.issue,
  );

  function openRunning(): void {
    if (review.runningId) void review.openRun(review.runningId);
  }
</script>

<ReviewTargets {review} />
<ReviewLenses {review} />

<section class="review-section">
  <h3 class="review-section-title">{t("Review mode")}</h3>
  <div class="review-list">
    {#each REVIEW_MODES as mode (mode)}
      <button
        type="button"
        class="review-choice"
        class:is-active={form.mode === mode}
        aria-pressed={form.mode === mode}
        onclick={() => (form.mode = mode)}
      >
        <span class="review-choice-main">
          <span class="review-choice-title">{modeLabel(mode)}</span>
          <span class="review-choice-detail">{modeHint(mode)}</span>
        </span>
        {#if form.mode === mode}
          <span class="review-choice-meta">{t("Agents: {0}", [review.plan.total])}</span>
        {/if}
      </button>
    {/each}
  </div>

  <h4 class="review-subtitle">{t("Review models")}</h4>
  <div class="review-models">
    {#each form.models as choice, index (index)}
      <div class="review-model">
        <ModelPicker
          {providers}
          provider={choice.provider}
          model={choice.model}
          ariaLabel={t("Review models")}
          onSelect={(provider, model) => form.setModel(index, provider, model)}
        />
        <button
          type="button"
          class="st-icon-btn"
          aria-label={t("Remove model")}
          data-tooltip={t("Remove model")}
          onclick={() => form.removeModel(index)}
        >
          <Icon name="x" size={12} />
        </button>
      </div>
    {/each}
    {#if form.models.length < REVIEW_MAX_MODELS}
      <ModelPicker
        {providers}
        provider=""
        model=""
        placeholder={form.models.length === 0 ? t("Project model") : t("Add model")}
        ariaLabel={t("Add model")}
        onSelect={(provider, model) => form.addModel(provider, model)}
      />
    {/if}
  </div>
  <p class="st-hint">
    {t("Different models catch different defects. A swarm runs every lens on each of them.")}
  </p>
</section>

<section class="review-section">
  <h3 class="review-section-title">{t("Review note")}</h3>
  <textarea
    class="st-textarea"
    rows="3"
    maxlength="4000"
    placeholder={t("Focus areas or context for reviewers")}
    bind:value={form.note}
  ></textarea>
</section>

<div class="review-start">
  {#if review.runningId}
    <button type="button" class="st-btn st-btn--danger" onclick={() => void review.stop()}>
      <Icon name="stop" size={13} />
      {t("Stop review")}
    </button>
    {#if review.activeRun?.id !== review.runningId}
      <button type="button" class="st-btn st-btn--quiet" onclick={openRunning}>
        {t("Review in progress")}
      </button>
    {/if}
  {:else}
    <button
      type="button"
      class="st-btn st-btn--primary"
      disabled={review.busy || issue !== null}
      onclick={() => void review.start()}
    >
      {t("Start review")}
    </button>
    {#if issue}
      <span class="st-hint">{startIssueLabel(issue, presetIssue)}</span>
    {/if}
  {/if}
</div>
