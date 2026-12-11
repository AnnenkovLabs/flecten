<script lang="ts">
  import { REVIEW_MAX_MODELS, REVIEW_MODES, type ReviewMode } from "../../../../shared/review";
  import { t } from "../../lib/i18n.svelte";
  import { modeHint, modeLabel, startIssueLabel } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import type { ProviderInfo } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ModelPicker from "../ModelPicker.svelte";
  import ReviewSegmented from "./ReviewSegmented.svelte";

  interface Props {
    review: ReviewStore;
    providers: ProviderInfo[];
  }

  let { review, providers }: Props = $props();

  const uid = $props.id();
  const BARS: Record<ReviewMode, number> = { single: 1, panel: 2, swarm: 3 };

  const form = $derived(review.form);
  const issue = $derived(review.startIssue);
  const presetIssue = $derived(
    review.overview?.presets.find((preset) => preset.kind === form.choice)?.issue,
  );
  const modes = $derived(
    REVIEW_MODES.map((mode) => ({
      value: mode,
      label: modeLabel(mode),
      hint: modeHint(mode),
      bars: BARS[mode],
    })),
  );
  /** Depth and models are rarely changed, so they open on request next to Start. */
  let tuning = $state(false);

  function openRunning(): void {
    if (review.runningId) void review.openRun(review.runningId);
  }
</script>

<div class="review-start">
  {#if tuning}
    <div class="review-tune" id={`review-tune-${uid}`}>
      <span class="review-subtitle">{t("Review mode")}</span>
      <ReviewSegmented
        label={t("Review mode")}
        options={modes}
        value={form.mode}
        onChange={(mode) => (form.mode = mode)}
      />
      <p class="st-hint">
        {modeHint(form.mode)}
        {t("Agents: {0}", [review.plan.total])}
      </p>

      <span class="review-subtitle">{t("Review models")}</span>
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
    </div>
  {/if}

  {#if review.runningId}
    <div class="review-start-row">
      <button type="button" class="st-btn st-btn--danger" onclick={() => void review.stop()}>
        <Icon name="stop" size={13} />
        {t("Stop review")}
      </button>
      {#if review.activeRun?.id !== review.runningId}
        <button type="button" class="st-btn st-btn--quiet" onclick={openRunning}>
          {t("Review in progress")}
        </button>
      {/if}
    </div>
  {:else}
    <div class="review-start-row">
      <button
        type="button"
        class="st-btn st-btn--primary review-start-main"
        disabled={review.busy || issue !== null}
        onclick={() => void review.start()}
      >
        {t("Start review")}
      </button>
      <button
        type="button"
        class="review-tune-toggle"
        class:is-open={tuning}
        aria-label={t("Review settings")}
        aria-expanded={tuning}
        aria-controls={`review-tune-${uid}`}
        data-tooltip={`${t("Review settings")}: ${modeLabel(form.mode)}`}
        onclick={() => (tuning = !tuning)}
      >
        <span class="rv-bars" aria-hidden="true">
          {#each [1, 2, 3] as bar (bar)}
            <i class:is-lit={bar <= BARS[form.mode]}></i>
          {/each}
        </span>
        <Icon name="chevron-down" size={12} />
      </button>
    </div>
    {#if issue}
      <span class="st-hint">{startIssueLabel(issue, presetIssue)}</span>
    {/if}
  {/if}
</div>
