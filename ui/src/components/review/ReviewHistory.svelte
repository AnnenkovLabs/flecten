<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import {
    modeLabel,
    statusLabel,
    targetLabel,
    timeLabel,
    verdictLabel,
  } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const dismissals = $derived(review.overview?.dismissals ?? []);

  /** The run whose delete button was pressed once: the second press deletes it. */
  let armed = $state<string | null>(null);

  function remove(id: string): void {
    if (armed !== id) {
      armed = id;
      return;
    }
    armed = null;
    void review.deleteRun(id);
  }
</script>

{#if review.runs.length === 0}
  <div class="review-empty">
    <Icon name="review" size={28} />
    <p>{t("Choose a target and start an independent code review.")}</p>
    <p class="st-hint">
      {review.overview?.rules
        ? t("Reviewers follow REVIEW.md from the project root")
        : t("Put a REVIEW.md in the project root to give reviewers your own rules.")}
    </p>
  </div>
{:else}
  <h3 class="review-section-title">{t("Review history")}</h3>
  <ul class="review-list">
    {#each review.runs as item (item.id)}
      <li class="review-history-item">
        <button type="button" class="review-choice" onclick={() => void review.openRun(item.id)}>
          <span class="review-choice-main">
            <span class="review-choice-title">{targetLabel(item.target)}</span>
            <span class="review-choice-detail">
              {modeLabel(item.mode)} · {timeLabel(item.createdAt)}
              {#if item.round > 1}· {t("Round {0}", [item.round])}{/if}
            </span>
          </span>
          <span class="review-choice-meta">
            {#if item.status !== "done"}
              {statusLabel(item.status)}
            {:else if item.incomplete}
              <span class="review-warn">{t("Incomplete review")}</span>
            {:else if item.verdict}
              <span class="review-verdict is-{item.verdict}">{verdictLabel(item.verdict)}</span>
            {/if}
            {#if item.score !== undefined}
              <span class="review-num">{item.score}</span>
            {/if}
          </span>
        </button>
        <button
          type="button"
          class={armed === item.id ? "st-btn st-btn--danger st-btn--sm" : "st-icon-btn"}
          aria-label={t("Delete review")}
          aria-pressed={armed === item.id}
          data-tooltip={armed === item.id ? t("Delete") : t("Delete review")}
          onkeydown={(event) => {
            if (event.key === "Escape" && armed) {
              event.preventDefault();
              event.stopPropagation();
              armed = null;
            }
          }}
          onblur={() => (armed = null)}
          onclick={() => remove(item.id)}
        >
          {#if armed === item.id}
            {t("Delete")}
          {:else}
            <Icon name="trash" size={13} />
          {/if}
        </button>
      </li>
    {/each}
  </ul>
{/if}

{#if dismissals.length > 0}
  <details class="review-intended">
    <summary class="review-section-title">{t("Marked as intended: {0}", [dismissals.length])}</summary>
    <ul class="review-list">
      {#each dismissals as item, index (index)}
        <li class="review-history-item">
          <span class="review-choice-main">
            <span class="review-choice-title">{item.title}</span>
            <span class="review-choice-detail">{item.file}</span>
          </span>
          <button
            type="button"
            class="st-btn st-btn--quiet st-btn--sm"
            onclick={() => void review.forget(item.file, item.title)}
          >
            {t("Reopen finding")}
          </button>
        </li>
      {/each}
    </ul>
  </details>
{/if}
