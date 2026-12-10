<script lang="ts">
  import { onMount } from "svelte";
  import { findingStanding } from "../../../../shared/review-findings";
  import { reviewPlanSize } from "../../../../shared/review-plan";
  import { t } from "../../lib/i18n.svelte";
  import { BUILTIN_LENSES, type ReviewStore } from "../../lib/review/store.svelte";
  import type { RunStore } from "../../lib/run.svelte";
  import Icon from "../Icon.svelte";
  import "./review.css";

  interface Props {
    review: ReviewStore;
    run: RunStore;
    onClose: () => void;
  }

  let { review, onClose }: Props = $props();
  let showRefuted = $state(false);

  onMount(() => {
    void review.refresh();
  });

  const plan = $derived(
    reviewPlanSize(
      review.mode,
      Math.max(1, review.allSelectedLenses.length),
      Math.max(1, review.models.length),
      review.overview?.projectFiles ?? 1,
      review.selectedLenses.includes("adversarial"),
    ),
  );

  const visibleFindings = $derived(
    (review.activeRun?.findings ?? []).filter((f) => {
      const standing = findingStanding(f, review.activeRun?.mode ?? "single");
      return standing === "finding" || standing === "question";
    }),
  );

  const refutedFindings = $derived(
    (review.activeRun?.findings ?? []).filter((f) => f.verification === "refuted"),
  );
</script>

<section class="review-panel" aria-label={t("Code review")}>
  <header class="review-header">
    <h2>{t("Code review")}</h2>
    <div class="review-actions">
      <button type="button" class="review-btn" onclick={() => void review.refresh()}>
        {t("Refresh")}
      </button>
      <button type="button" class="review-btn" onclick={onClose} aria-label={t("Close")}>
        <Icon name="x" size={14} />
      </button>
    </div>
  </header>

  <div class="review-body">
    <aside class="review-setup">
      <div>
        <h3 class="review-section-title">{t("Review target")}</h3>
        <div class="review-presets">
          {#each review.overview?.presets ?? [] as preset (preset.kind)}
            <button
              type="button"
              class="review-choice"
              class:is-active={review.target.kind === preset.kind}
              disabled={Boolean(preset.issue)}
              onclick={() => (review.target = { kind: preset.kind })}
            >
              <span>{preset.kind}</span>
              <span class="review-meta">
                {#if preset.issue}{preset.issue}{:else}{preset.files}f +{preset.additions} -{preset.deletions}{/if}
              </span>
            </button>
          {/each}
          <button
            type="button"
            class="review-choice"
            class:is-active={review.target.kind === "project"}
            onclick={() => (review.target = { kind: "project" })}
          >
            <span>{t("Whole project")}</span>
            <span class="review-meta">{review.overview?.projectFiles ?? 0}</span>
          </button>
        </div>
      </div>

      <div>
        <h3 class="review-section-title">{t("Review lenses")}</h3>
        <div class="review-lenses">
          {#each BUILTIN_LENSES as lens (lens)}
            <button
              type="button"
              class="review-chip"
              class:is-active={review.selectedLenses.includes(lens)}
              onclick={() => review.toggleLens(lens)}
            >
              {lens}
            </button>
          {/each}
        </div>
      </div>

      <div>
        <h3 class="review-section-title">{t("Review mode")}</h3>
        <div class="review-modes">
          {#each ["single", "panel", "swarm"] as const as m (m)}
            <button
              type="button"
              class="review-choice"
              class:is-active={review.mode === m}
              onclick={() => (review.mode = m)}
            >
              <span>{m}</span>
              <span class="review-meta">
                {#if review.mode === m}{plan.total}x{/if}
              </span>
            </button>
          {/each}
        </div>
      </div>

      <div>
        <h3 class="review-section-title">{t("Review note")}</h3>
        <textarea
          class="review-note"
          rows="3"
          bind:value={review.note}
          placeholder={t("Focus areas or context for reviewers")}
        ></textarea>
      </div>

      <div class="review-actions">
        {#if review.activeRun?.status === "running"}
          <button type="button" class="review-btn" onclick={() => void review.stop()}>
            {t("Stop review")}
          </button>
        {:else}
          <button
            type="button"
            class="review-btn is-primary"
            disabled={review.busy}
            onclick={() => void review.start()}
          >
            {t("Start review")}
          </button>
        {/if}
        <button type="button" class="review-btn" onclick={() => void review.requestSuggestions()}>
          {t("Suggest scope")}
        </button>
      </div>

      {#if review.runs.length > 0}
        <div class="review-history">
          <h3 class="review-section-title">{t("Review history")}</h3>
          {#each review.runs as item (item.id)}
            <button
              type="button"
              class="review-choice"
              class:is-active={review.activeRun?.id === item.id}
              onclick={() => void review.openRun(item.id)}
            >
              <span>{item.target.kind} · {item.mode}</span>
              <span class="review-meta">{item.score ?? "..."}</span>
            </button>
          {/each}
        </div>
      {/if}
    </aside>

    <main class="review-results">
      {#if review.error}
        <p class="review-error">{review.error}</p>
      {/if}

      {#if review.activeRun}
        <div class="review-finding">
          <div class="review-finding-head">
            <strong>{review.activeRun.verdict ?? review.activeRun.stage}</strong>
            <span class="review-meta">
              {review.activeRun.status} · {review.activeRun.coverage.reviewed}/{review.activeRun.coverage.total}
              {#if review.activeRun.score !== undefined} · {review.activeRun.score}/100{/if}
            </span>
          </div>
          {#if review.activeRun.summary}
            <p>{review.activeRun.summary}</p>
          {/if}
        </div>

        {#each visibleFindings as finding (finding.id)}
          <article class="review-finding">
            <div class="review-finding-head">
              <strong>{finding.title}</strong>
              <span class="review-badge is-{finding.severity}">{finding.severity} · {finding.confidence}%</span>
            </div>
            <button
              type="button"
              class="review-meta"
              onclick={() => review.openFile(finding.file, finding.startLine)}
            >
              {finding.file}:{finding.startLine}-{finding.endLine}
            </button>
            <p>{finding.body}</p>
            {#if finding.evidence}
              <pre class="review-evidence"><code>{finding.evidence}</code></pre>
            {/if}
            <div class="review-actions">
              <button type="button" class="review-btn is-primary" onclick={() => void review.triage([finding.id], "fixing")}>
                {t("Fix with agent")}
              </button>
              <button type="button" class="review-btn" onclick={() => void review.triage([finding.id], "intended")}>
                {t("Intended")}
              </button>
              <button type="button" class="review-btn" onclick={() => void review.triage([finding.id], "wrong")}>
                {t("Dismiss")}
              </button>
            </div>
          </article>
        {/each}

        {#if refutedFindings.length > 0}
          <button type="button" class="review-btn" onclick={() => (showRefuted = !showRefuted)}>
            {t("Refuted findings")} ({refutedFindings.length})
          </button>
          {#if showRefuted}
            {#each refutedFindings as finding (finding.id)}
              <div class="review-finding">
                <strong>{finding.title}</strong>
                <span class="review-meta">{finding.verificationReason ?? ""}</span>
              </div>
            {/each}
          {/if}
        {/if}
      {:else}
        <p class="review-meta">{t("Choose a target and start an independent code review.")}</p>
      {/if}
    </main>
  </div>
</section>
