<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import type { ProviderInfo } from "../../lib/types";
  import ReviewLenses from "./ReviewLenses.svelte";
  import ReviewScope from "./ReviewScope.svelte";
  import ReviewStart from "./ReviewStart.svelte";
  import "./review-setup.css";
  import "./review-setup-controls.css";

  interface Props {
    review: ReviewStore;
    providers: ProviderInfo[];
  }

  let { review, providers }: Props = $props();
</script>

<!-- Two questions only: what to review and what to look for. Depth sits next to Start. -->
<section class="review-step">
  <h3 class="review-step-title">{t("What to review")}</h3>
  <ReviewScope {review} />
</section>

<section class="review-step">
  <h3 class="review-step-title">{t("What to look for")}</h3>
  <ReviewLenses {review} />
</section>

<ReviewStart {review} {providers} />
