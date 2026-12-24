<script lang="ts">
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";

  let { atlas }: { atlas: AtlasStore } = $props();
  const doc = $derived(atlas.view === "doc" ? atlas.doc : undefined);
</script>

{#if atlas.error || doc?.error}
  <div role="alert" class="at-bar">
    <span>{atlas.error || doc?.error}</span>
    <button class="st-btn" onclick={() => { atlas.error = ""; if (doc) doc.error = ""; }}>{t("Close")}</button>
  </div>
{/if}
{#if doc?.theirs}
  <div class="at-bar" role="status">
    <span>{t("This page was also changed outside Flecten")}</span>
    <button class="st-btn" onclick={() => doc?.resolve(false)}>{t("Load that version")}</button>
    <button class="st-btn" onclick={() => doc?.resolve(true)}>{t("Keep mine")}</button>
  </div>
{/if}
