<script lang="ts">
  import { crossModel, type FindingStanding } from "../../../../shared/review-findings";
  import type { ReviewFinding } from "../../../../shared/review-run";
  import { t } from "../../lib/i18n.svelte";
  import { lensName, severityLabel, triageLabel } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";

  interface Props {
    review: ReviewStore;
    finding: ReviewFinding;
    standing: FindingStanding;
  }

  let { review, finding, standing }: Props = $props();

  const lines = $derived(
    finding.endLine > finding.startLine
      ? `${finding.startLine}-${finding.endLine}`
      : String(finding.startLine),
  );
</script>

<article class="review-finding">
  <header class="review-finding-head">
    <span class="review-severity is-{finding.severity}">{severityLabel(finding.severity)}</span>
    <strong class="review-finding-title">{finding.title}</strong>
    <span class="st-hint review-num">{finding.confidence}%</span>
  </header>
  <button
    type="button"
    class="review-link st-mono"
    onclick={() => review.openFile(finding.file, finding.startLine)}
  >
    {finding.file}:{lines}
  </button>
  <p class="review-finding-body">{finding.body}</p>
  {#if finding.evidence}
    <pre class="review-evidence"><code>{finding.evidence}</code></pre>
  {/if}
  {#if finding.suggestion}
    <p class="review-finding-body">
      <span class="st-label">{t("Suggested fix")}</span>
      {finding.suggestion}
    </p>
  {/if}
  {#if finding.verificationReason}
    <p class="st-hint">{t("Verifier: {0}", [finding.verificationReason])}</p>
  {/if}
  <div class="review-row">
    {#if finding.lens}
      <span class="st-badge">{lensName(finding.lens)}</span>
    {/if}
    {#if crossModel(finding)}
      <span class="st-badge st-badge--ok">{t("Several models agree")}</span>
    {/if}
    {#if finding.preExisting}
      <span class="st-badge">{t("Existed before the change")}</span>
    {/if}
    {#if !finding.inChange}
      <span class="st-badge">{t("Outside the changed lines")}</span>
    {/if}
    {#if !finding.anchored}
      <span class="st-badge st-badge--error">{t("Quote not found in the file")}</span>
    {/if}
    {#if finding.triage !== "open"}
      <span class="st-badge">{triageLabel(finding.triage)}</span>
    {/if}
  </div>
  {#if standing === "dismissed"}
    <div class="review-row">
      <button
        type="button"
        class="st-btn st-btn--quiet st-btn--sm"
        onclick={() => void review.triage([finding.id], "open")}
      >
        {triageLabel("open")}
      </button>
    </div>
  {:else if standing !== "refuted"}
    <div class="review-row">
      <button
        type="button"
        class="st-btn st-btn--primary st-btn--sm"
        onclick={() => void review.triage([finding.id], "fixing")}
      >
        {t("Fix with agent")}
      </button>
      <button
        type="button"
        class="st-btn st-btn--quiet st-btn--sm"
        data-tooltip={t("Remembered for this project: reviewers will not raise it again")}
        onclick={() => void review.triage([finding.id], "intended")}
      >
        {triageLabel("intended")}
      </button>
      <button
        type="button"
        class="st-btn st-btn--quiet st-btn--sm"
        onclick={() => void review.triage([finding.id], "wrong")}
      >
        {triageLabel("wrong")}
      </button>
      <button
        type="button"
        class="st-btn st-btn--quiet st-btn--sm"
        onclick={() => void review.triage([finding.id], "later")}
      >
        {triageLabel("later")}
      </button>
    </div>
  {/if}
</article>
