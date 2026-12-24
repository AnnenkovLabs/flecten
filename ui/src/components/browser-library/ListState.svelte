<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    /** Something was read at least once. */
    loaded: boolean;
    error: string;
    empty?: boolean;
    emptyText?: string;
    onRetry: () => void;
    children: Snippet;
  }

  let { loaded, error, empty = false, emptyText = "", onRetry, children }: Props = $props();
</script>

{#if !loaded && error}
  <div class="st-empty" role="alert">
    <span>{t("Could not load this.")}</span>
    <span class="st-hint">{error}</span>
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={onRetry}>{t("Retry")}</button>
  </div>
{:else if !loaded}
  <p class="st-empty" role="status">{t("Loading…")}</p>
{:else}
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
  {#if empty}
    <p class="st-empty" role="status">{emptyText}</p>
  {:else}
    {@render children()}
  {/if}
{/if}
