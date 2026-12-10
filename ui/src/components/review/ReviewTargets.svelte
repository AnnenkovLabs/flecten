<script lang="ts">
  import type { ReviewSuggestions } from "../../../../shared/review-run";
  import { t } from "../../lib/i18n.svelte";
  import { presetIssueLabel, presetLabel, timeLabel } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const form = $derived(review.form);
  const overview = $derived(review.overview);
  const suggestions = $derived(review.suggestions);
  const suggesting = $derived(suggestions?.status === "running");

  /** A suggested session says what to check: that becomes the note unless one is written. */
  function chooseSuggested(session: ReviewSuggestions["sessions"][number]): void {
    form.chooseSession(session.sessionId, session.title, session.files);
    if (!form.note.trim()) form.note = session.verify;
  }
</script>

<section class="review-section">
  <h3 class="review-section-title">{t("Review target")}</h3>
  <div class="review-list">
    {#if overview?.git === false}
      <span class="st-hint">{presetIssueLabel("no-git")}</span>
    {:else}
      {#each overview?.presets ?? [] as preset (preset.kind)}
        <button
          type="button"
          class="review-choice"
          class:is-active={form.choice === preset.kind}
          aria-pressed={form.choice === preset.kind}
          disabled={Boolean(preset.issue)}
          onclick={() => form.choose(preset.kind)}
        >
          <span class="review-choice-main">
            <span class="review-choice-title">{presetLabel(preset.kind)}</span>
            {#if preset.detail && !preset.issue}
              <span class="review-choice-detail">{preset.detail}</span>
            {/if}
          </span>
          <span class="review-choice-meta">
            {#if preset.issue}
              {presetIssueLabel(preset.issue)}
            {:else}
              {t("Files: {0}", [preset.files])}
              <span class="review-add">+{preset.additions}</span>
              <span class="review-del">-{preset.deletions}</span>
            {/if}
          </span>
        </button>
      {/each}
    {/if}
    <button
      type="button"
      class="review-choice"
      class:is-active={form.choice === "project"}
      aria-pressed={form.choice === "project"}
      onclick={() => form.choose("project")}
    >
      <span class="review-choice-title">{t("Whole project")}</span>
      <span class="review-choice-meta">{t("Files: {0}", [overview?.projectFiles ?? 0])}</span>
    </button>
  </div>

  {#if overview?.git !== false}
    <label class="review-field" class:is-active={form.choice === "range"}>
      <span class="st-label">{t("Commit or range")}</span>
      <input
        class="st-input st-mono"
        type="text"
        spellcheck="false"
        autocomplete="off"
        placeholder="HEAD~3..HEAD"
        value={form.rangeText}
        onfocus={() => form.choose("range")}
        oninput={(event) => form.typeRange(event.currentTarget.value)}
      />
    </label>
  {/if}

  <label class="review-field" class:is-active={form.choice === "paths"}>
    <span class="st-label">{t("Folders and files")}</span>
    <input
      class="st-input st-mono"
      type="text"
      spellcheck="false"
      autocomplete="off"
      placeholder="src/auth, src/pages/login.tsx"
      value={form.pathsText}
      onfocus={() => form.choose("paths")}
      oninput={(event) => form.typePaths(event.currentTarget.value)}
    />
    <span class="st-hint">{t("Separate paths with commas. Globs work.")}</span>
  </label>

  {#if overview && overview.sessions.length > 0}
    <h4 class="review-subtitle">{t("Agent sessions in this project")}</h4>
    <div class="review-list">
      {#each overview.sessions as session (session.id)}
        <button
          type="button"
          class="review-choice"
          class:is-active={form.choice === "session" && form.session?.id === session.id}
          aria-pressed={form.choice === "session" && form.session?.id === session.id}
          disabled={session.files === 0}
          onclick={() => form.chooseSession(session.id, session.title, session.files)}
        >
          <span class="review-choice-main">
            <span class="review-choice-title">{session.title}</span>
            <span class="review-choice-detail">{timeLabel(session.updatedAt)}</span>
          </span>
          <span class="review-choice-meta">{t("Files: {0}", [session.files])}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="review-row">
    <button
      type="button"
      class="st-btn st-btn--quiet st-btn--sm"
      disabled={suggesting}
      onclick={() => void review.suggest()}
    >
      <Icon name="spark" size={13} />
      {suggesting ? t("Studying the project...") : t("Suggest scope")}
    </button>
    {#if suggestions?.status === "failed"}
      <span class="st-error">{suggestions.error ?? t("Could not suggest scopes")}</span>
    {/if}
  </div>

  {#if suggestions && suggestions.areas.length + suggestions.sessions.length > 0}
    <h4 class="review-subtitle">{t("Suggested by the agent")}</h4>
    <div class="review-list">
      {#each suggestions.areas as area, index (index)}
        <button
          type="button"
          class="review-choice"
          class:is-active={form.choice === "paths" && form.area?.title === area.title}
          aria-pressed={form.choice === "paths" && form.area?.title === area.title}
          onclick={() => form.chooseArea(area.title, area.paths, area.files)}
        >
          <span class="review-choice-main">
            <span class="review-choice-title">{area.title}</span>
            <span class="review-choice-detail">{area.reason}</span>
          </span>
          <span class="review-choice-meta">{t("Files: {0}", [area.files])}</span>
        </button>
      {/each}
      {#each suggestions.sessions as session, index (index)}
        <button
          type="button"
          class="review-choice"
          class:is-active={form.choice === "session" && form.session?.id === session.sessionId}
          aria-pressed={form.choice === "session" && form.session?.id === session.sessionId}
          onclick={() => chooseSuggested(session)}
        >
          <span class="review-choice-main">
            <span class="review-choice-title">{session.title}</span>
            <span class="review-choice-detail">{session.verify}</span>
          </span>
          <span class="review-choice-meta">{t("Files: {0}", [session.files])}</span>
        </button>
      {/each}
    </div>
  {/if}
</section>
