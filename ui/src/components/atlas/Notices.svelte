<script lang="ts">
  import { proposalDiff } from "../../lib/atlas/diff";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import DiffFile from "../DiffFile.svelte";

  let { atlas }: { atlas: AtlasStore } = $props();
  const doc = $derived(atlas.view === "doc" ? atlas.doc : undefined);
  let comparing = $state(false);
  // A page shows what the agent suggests in its own sheet; a canvas has none.
  const canvas = $derived(doc?.location.path.endsWith(".canvas") ? doc : undefined);
  const suggestion = $derived(canvas?.review ?? canvas?.proposals[0]);
</script>

{#if atlas.error || doc?.error}
  <div role="alert" class="at-bar">
    <span>{atlas.error || doc?.error}</span>
    <button class="st-btn" onclick={() => { atlas.error = ""; if (doc) doc.error = ""; }}>{t("Close")}</button>
  </div>
{/if}
{#if doc?.theirs}
  <div class="at-bar" role="status">
    <span>{t("This page was also changed elsewhere")}</span>
    <button class="st-btn" aria-expanded={comparing} onclick={() => (comparing = !comparing)}>{t("Show differences")}</button>
    <button class="st-btn" onclick={() => doc?.resolve(false)}>{t("Load that version")}</button>
    <button class="st-btn" onclick={() => doc?.resolve(true)}>{t("Keep mine")}</button>
  </div>
{/if}
{#if doc?.theirs && comparing}
  <!-- Removed lines are the other version's, added lines are the ones here. -->
  <div class="compare">
    <DiffFile file={proposalDiff({ base: doc.theirs.text, text: doc.text, path: doc.location.path })} />
  </div>
{/if}

{#if canvas && suggestion}
  <div class="at-bar" role="status">
    <span>{t("The agent suggests a change")}{suggestion.summary ? `: ${suggestion.summary}` : ""}</span>
    {#if canvas.review}
      <button class="st-btn st-btn--primary" onclick={() => canvas.decide(true)}>{t("Accept")}</button>
      <button class="st-btn" onclick={() => canvas.decide(false)}>{t("Decline")}</button>
      <button class="st-btn" onclick={() => (canvas.review = undefined)}>{t("Close")}</button>
    {:else}
      <button class="st-btn st-btn--primary" onclick={() => (canvas.review = suggestion)}>{t("Review")}</button>
    {/if}
  </div>
{/if}
{#if canvas?.review}
  <div class="compare"><DiffFile file={proposalDiff(canvas.review)} /></div>
{/if}

<style>
  .compare { max-height: 40vh; overflow: auto; border-bottom: 1px solid var(--line); }
  .compare :global(.hunk-lines), .compare :global(.dl) { width: auto; }
  .compare :global(.dl) { grid-template-columns: 34px 34px 16px minmax(0, 1fr); }
  .compare :global(.lt) { white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
