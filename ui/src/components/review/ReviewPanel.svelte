<script lang="ts">
  import { phone } from "../../lib/phone.svelte";
  import { untrack } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import type { RunStore } from "../../lib/run.svelte";
  import Icon from "../Icon.svelte";
  import ReviewHistory from "./ReviewHistory.svelte";
  import ReviewRunView from "./ReviewRunView.svelte";
  import ReviewSetup from "./ReviewSetup.svelte";
  import "./review.css";

  interface Props {
    review: ReviewStore;
    run: RunStore;
    onClose: () => void;
  }

  let { review, run, onClose }: Props = $props();

  $effect(() => {
    const project = run.front.key;
    if (run.connection !== "ready") return;
    untrack(() => void review.openFor(project));
  });
</script>

<section class="review-panel" aria-label={t("Code review")}>
  {#if !phone.current}<header class="review-head">
    <div class="review-head-title">
      <Icon name="review" size={16} />
      <h2>{t("Code review")}</h2>
      {#if review.overview?.branch}
        <span class="st-badge" data-tooltip={review.overview.branch}>
          <Icon name="branch" size={12} />
          <span>{review.overview.branch}</span>
        </span>
      {/if}
    </div>
    <div class="review-head-actions">
      <button
        type="button"
        class="st-icon-btn"
        aria-label={t("Refresh")}
        data-tooltip={t("Refresh")}
        disabled={review.busy}
        onclick={() => void review.refresh()}
      >
        <Icon name="refresh" size={14} />
      </button>
      <button
        type="button"
        class="st-icon-btn"
        aria-label={t("Close")}
        data-tooltip={t("Back to chat")}
        onclick={onClose}
      >
        <Icon name="x" size={15} />
      </button>
    </div>
  </header>{/if}

  {#if review.error}
    <p class="review-error" role="alert">{review.error}</p>
  {/if}

  <div class="review-body">
    <aside class="review-setup" aria-label={t("Review target")}>
      <ReviewSetup {review} providers={run.info?.providers ?? []} />
    </aside>
    <div class="review-main" aria-busy={review.busy}>
      {#if review.activeRun}
        <ReviewRunView {review} run={review.activeRun} />
      {:else}
        <ReviewHistory {review} />
      {/if}
    </div>
  </div>
</section>
