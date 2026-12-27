<script lang="ts">
  import { countLabel } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import { timeLabel } from "../../lib/review/labels";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";
  import LiveGlow from "../LiveGlow.svelte";

  interface Props {
    review: ReviewStore;
  }

  interface SessionPick {
    id: string;
    title: string;
    files: number;
    detail: string;
    verify: string;
  }

  let { review }: Props = $props();

  const RECENT_SESSIONS = 3;
  const SLOTS = [0, 1, 2];

  const form = $derived(review.form);
  const suggestions = $derived(review.suggestions);
  const generating = $derived(review.generating);
  const failed = $derived(suggestions?.status === "failed");
  const areas = $derived(suggestions?.areas ?? []);
  /** Sessions the agent proposed say what to verify. Without them, recent work is offered as is. */
  const sessions = $derived.by((): SessionPick[] => {
    const proposed = suggestions?.sessions ?? [];
    if (proposed.length > 0 || generating) {
      return proposed.map((item) => ({
        id: item.sessionId,
        title: item.title,
        files: item.files,
        detail: item.verify,
        verify: item.verify,
      }));
    }
    return (review.overview?.sessions ?? [])
      .filter((item) => item.files > 0)
      .slice(0, RECENT_SESSIONS)
      .map((item) => ({
        id: item.id,
        title: item.title,
        files: item.files,
        detail: timeLabel(item.updatedAt),
        verify: "",
      }));
  });

  function isArea(title: string): boolean {
    return form.choice === "paths" && form.area?.title === title;
  }

  function isSession(id: string): boolean {
    return form.choice === "session" && form.session?.id === id;
  }
</script>

<div class="review-picks">
  {#if generating}
    <!-- Places for what the agent is still writing: the shared surface shader under skeletons. -->
    <div class="review-generating" aria-busy="true">
      <LiveGlow activity={0.85} />
      {#each SLOTS as slot (slot)}
        <div class="review-skeleton" aria-hidden="true">
          <span class="review-skeleton-line is-title"></span>
          <span class="review-skeleton-line"></span>
          <span class="review-skeleton-line is-short"></span>
        </div>
      {/each}
      <span class="review-generating-label" role="status">{t("Studying the project...")}</span>
    </div>
  {/if}

  {#if areas.length > 0}
    <h4 class="review-subtitle">{t("Parts of the project")}</h4>
    <div class="review-tiles">
      {#each areas as area, index (index)}
        {@const on = isArea(area.title)}
        <button
          type="button"
          class="review-tile"
          class:is-active={on}
          aria-pressed={on}
          onclick={() => form.chooseArea(area.title, area.paths, area.files)}
        >
          <span class="review-tile-title">{area.title}</span>
          {#if area.reason}
            <span class="review-tile-detail">{area.reason}</span>
          {/if}
          <span class="review-tile-meta">{countLabel(area.files, "file")}</span>
        </button>
      {/each}
    </div>
  {/if}

  {#if sessions.length > 0}
    <h4 class="review-subtitle">{t("After agent work")}</h4>
    <div class="review-tiles">
      {#each sessions as session (session.id)}
        {@const on = isSession(session.id)}
        <button
          type="button"
          class="review-tile"
          class:is-active={on}
          aria-pressed={on}
          onclick={() =>
            form.chooseSession(session.id, session.title, session.files, session.verify)}
        >
          <span class="review-tile-title">{session.title}</span>
          {#if session.detail}
            <span class="review-tile-detail">{session.detail}</span>
          {/if}
          <span class="review-tile-meta">{countLabel(session.files, "file")}</span>
        </button>
      {/each}
    </div>
  {/if}

  <button
    type="button"
    class="review-tile is-wide"
    class:is-active={form.choice === "project"}
    aria-pressed={form.choice === "project"}
    onclick={() => form.choose("project")}
  >
    <span class="review-tile-title">{t("Whole project")}</span>
    <span class="review-tile-meta">{countLabel(review.overview?.projectFiles ?? 0, "file")}</span>
  </button>

  {#if generating}
    <div class="review-row">
      <button type="button" class="review-more" onclick={() => void review.stopSuggesting()}>
        <Icon name="stop" size={12} />
        {t("Stop")}
      </button>
    </div>
  {:else}
    <div class="review-row">
      {#if failed}
        <span class="st-hint" data-tooltip={suggestions?.error}>{t("Could not suggest scopes")}</span>
      {/if}
      <button type="button" class="review-more" onclick={() => void review.suggest()}>
        <Icon name="spark" size={12} />
        {t("Suggest again")}
      </button>
    </div>
  {/if}
</div>
