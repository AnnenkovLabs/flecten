<script lang="ts">
  import { type FindingStanding, findingStanding } from "../../../../shared/review-findings";
  import type { ReviewFinding, ReviewRun } from "../../../../shared/review-run";
  import { t } from "../../lib/i18n.svelte";
  import { formatModelName } from "../../lib/model-name";
  import {
    jobLabel,
    modeLabel,
    noteLabel,
    skipLabel,
    stageLabel,
    standingLabel,
    statusLabel,
    targetLabel,
    timeLabel,
    verdictLabel,
  } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";
  import ReviewFindingCard from "./ReviewFindingCard.svelte";
  import "./review-run.css";

  interface Props {
    review: ReviewStore;
    run: ReviewRun;
  }

  let { review, run }: Props = $props();

  const GROUPS: FindingStanding[] = ["finding", "question", "weak", "refuted", "dismissed"];

  /** What the review does not stand behind starts folded. */
  let open = $state<Record<FindingStanding, boolean>>({
    finding: true,
    question: true,
    weak: false,
    refuted: false,
    dismissed: false,
  });
  let showCoverage = $state(false);

  const running = $derived(run.status === "running");
  const groups = $derived.by(() => {
    const map: Record<FindingStanding, ReviewFinding[]> = {
      finding: [],
      question: [],
      weak: [],
      refuted: [],
      dismissed: [],
    };
    for (const finding of run.findings) map[findingStanding(finding, run.mode)].push(finding);
    return map;
  });
  /** An incomplete run is never called clean: it names its status instead. */
  const verdict = $derived.by(() => {
    if (running || run.status === "failed" || !run.verdict) return null;
    return run.incomplete && run.verdict === "clean" ? null : run.verdict;
  });
  const headline = $derived.by(() => {
    if (running) return stageLabel(run.stage);
    return verdict ? verdictLabel(verdict) : statusLabel(run.status);
  });
  const fixable = $derived(review.fixable);

  function modelName(key: string): string {
    return formatModelName(key.slice(key.indexOf("/") + 1));
  }
</script>

<div class="review-run">
  <div class="review-run-head">
    <button type="button" class="st-btn st-btn--quiet st-btn--sm" onclick={() => review.closeRun()}>
      {t("Review history")}
    </button>
    <div class="review-run-title">
      <strong>{targetLabel(run.target)}</strong>
      <span class="st-hint">
        {modeLabel(run.mode)} · {timeLabel(run.createdAt)}
        {#if run.scope}· {t("Files: {0}", [run.scope.files])}{/if}
      </span>
    </div>
  </div>

  <div class="review-summary is-{verdict ?? 'pending'}">
    <div class="review-summary-main">
      {#if running}
        <span class="review-spinner" aria-hidden="true"></span>
      {/if}
      <strong>{headline}</strong>
      {#if verdict && run.status === "stopped"}
        <span class="st-badge">{statusLabel("stopped")}</span>
      {/if}
      {#if !running && run.score !== undefined}
        <span class="review-score review-num" data-tooltip={t("Review score")}>{run.score}/100</span>
      {/if}
    </div>
    {#if run.error}
      <p class="st-error">{run.error}</p>
    {/if}
    {#if !running && run.incomplete}
      <p class="review-warn">{t("The review is incomplete: a clean result cannot be trusted.")}</p>
    {/if}
    {#if run.round >= 3}
      <p class="review-warn">{t("Round {0}: expect mostly noise", [run.round])}</p>
    {/if}
    {#each run.notes as note, index (index)}
      <p class="st-hint">{noteLabel(note)}</p>
    {/each}
    {#if run.summary}
      <p class="review-summary-text">{run.summary}</p>
    {/if}
  </div>

  {#if run.jobs.length > 0}
    <div class="review-jobs">
      {#each run.jobs as job (job.id)}
        <span class="review-job is-{job.status}" data-tooltip={job.error ?? modelName(job.model)}>
          <span class="review-job-dot" aria-hidden="true"></span>
          {jobLabel(job)}
          <span class="review-job-model">{modelName(job.model)}</span>
          {#if job.findings !== undefined}
            <span class="review-num">{job.findings}</span>
          {/if}
        </span>
      {/each}
    </div>
  {/if}

  <div class="review-coverage">
    <button
      type="button"
      class="review-fold"
      aria-expanded={showCoverage}
      onclick={() => (showCoverage = !showCoverage)}
    >
      <Icon name={showCoverage ? "chevron-down" : "chevron-right"} size={12} />
      {t("Files read: {0} of {1}", [run.coverage.reviewed, run.coverage.total])}
      {#if run.coverage.unreviewedCount > 0}
        <span class="review-warn">{t("Not read: {0}", [run.coverage.unreviewedCount])}</span>
      {/if}
      {#if run.coverage.skippedCount > 0}
        <span class="st-hint">{t("Skipped: {0}", [run.coverage.skippedCount])}</span>
      {/if}
    </button>
    {#if showCoverage}
      <div class="review-coverage-body">
        {#if run.coverage.unreviewed.length > 0}
          <h5>{t("Not read: {0}", [run.coverage.unreviewedCount])}</h5>
          <ul class="review-files">
            {#each run.coverage.unreviewed as path, index (index)}
              <li>
                <button type="button" class="review-link st-mono" onclick={() => review.openFile(path)}>
                  {path}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
        {#if run.coverage.skipped.length > 0}
          <h5>{t("Skipped: {0}", [run.coverage.skippedCount])}</h5>
          <ul class="review-files">
            {#each run.coverage.skipped as item, index (index)}
              <li>
                <span class="st-mono">{item.path}</span>
                <span class="st-hint">{item.detail ?? skipLabel(item.reason)}</span>
              </li>
            {/each}
          </ul>
        {/if}
        <p class="st-hint">{t("Tokens: {0} in, {1} out", [run.usage.input, run.usage.output])}</p>
      </div>
    {/if}
  </div>

  {#if fixable.length > 1}
    <div class="review-row">
      <button
        type="button"
        class="st-btn st-btn--primary st-btn--sm"
        onclick={() => void review.triage(fixable, "fixing")}
      >
        {t("Fix all with agent ({0})", [fixable.length])}
      </button>
    </div>
  {/if}

  {#each GROUPS as standing (standing)}
    {#if groups[standing].length > 0}
      <section class="review-group">
        <button
          type="button"
          class="review-fold"
          aria-expanded={open[standing]}
          onclick={() => (open[standing] = !open[standing])}
        >
          <Icon name={open[standing] ? "chevron-down" : "chevron-right"} size={12} />
          {standingLabel(standing)}
          <span class="st-badge">{groups[standing].length}</span>
        </button>
        {#if open[standing]}
          {#each groups[standing] as finding (finding.id)}
            <ReviewFindingCard {review} {finding} {standing} />
          {/each}
        {/if}
      </section>
    {/if}
  {/each}

  {#if run.status === "done" && run.findings.length === 0}
    <p class="st-hint">{t("The reviewers raised no findings.")}</p>
  {/if}
</div>
