<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { ReviewStore } from "../../lib/review/store.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const form = $derived(review.form);
</script>

<!-- Free words are the right control here: the agent turns them into files before the review. -->
<label class="review-brief" class:is-filled={form.briefText.trim().length > 0}>
  <textarea
    class="review-brief-input"
    rows="4"
    maxlength="2000"
    placeholder={t("For example: the sign-in form and password reset")}
    aria-label={t("Describe what to review")}
    value={form.briefText}
    oninput={(event) => form.typeBrief(event.currentTarget.value)}
  ></textarea>
  <span class="st-hint">{t("The agent finds the files itself.")}</span>
</label>
