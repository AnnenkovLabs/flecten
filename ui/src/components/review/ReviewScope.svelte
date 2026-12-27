<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { ScopeTab } from "../../lib/review/setup";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import ReviewBrief from "./ReviewBrief.svelte";
  import ReviewChangeRail from "./ReviewChangeRail.svelte";
  import ReviewPicks from "./ReviewPicks.svelte";
  import ReviewSegmented from "./ReviewSegmented.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const form = $derived(review.form);
  const overview = $derived(review.overview);
  /** A folder without git has no change history to pick from, so that way is not offered. */
  const tabs = $derived.by(() => {
    const list: { value: ScopeTab; label: string }[] = [];
    if (overview?.git) list.push({ value: "changes", label: t("Recent changes") });
    list.push({ value: "picks", label: t("Agent picks") });
    list.push({ value: "brief", label: t("In my words") });
    return list;
  });
  const tab = $derived(form.tab === "changes" && !overview?.git ? "picks" : form.tab);

  function open(next: ScopeTab): void {
    form.openTab(next, review.overview, review.suggestions);
  }
</script>

{#if !overview && !review.error}
  <div class="review-skeleton is-bar" aria-hidden="true"></div>
  <div class="review-skeleton" aria-hidden="true">
    <span class="review-skeleton-line is-title"></span>
    <span class="review-skeleton-line"></span>
  </div>
{:else}
  {#if overview?.gitError}
    <p class="st-error" role="alert">{t("Git failed: {0}", [overview.gitError])}</p>
  {/if}
  <ReviewSegmented label={t("What to review")} options={tabs} value={tab} onChange={open} />
  {#if tab === "changes"}
    <ReviewChangeRail {review} />
  {:else if tab === "brief"}
    <ReviewBrief {review} />
  {:else}
    <ReviewPicks {review} />
  {/if}
{/if}
