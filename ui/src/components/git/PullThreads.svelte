<script lang="ts">
  import type { PullDetail } from "../../../../shared/git";
  import { t } from "../../lib/i18n.svelte";
  import type { GitStore } from "../../lib/git/store.svelte";
  import PullThread from "./PullThread.svelte";

  let { git, detail, onOpenFile }: {
    git: GitStore;
    detail: PullDetail;
    onOpenFile?: ((path: string, line?: number) => void) | undefined;
  } = $props();

  const open = $derived(detail.threads.filter((thread) => !thread.resolved));
  const resolved = $derived(detail.threads.filter((thread) => thread.resolved));
</script>

{#if detail.threads.length}
  <section class="pr-section">
    <h3>{t("Review threads")}</h3>
    <ul class="pr-list">
      {#each open as thread (thread.id)}
        <li><PullThread {git} {detail} {thread} {onOpenFile} /></li>
      {/each}
    </ul>
    {#if resolved.length}
      <details>
        <summary>{t("Resolved: {0}", [resolved.length])}</summary>
        <ul class="pr-list">
          {#each resolved as thread (thread.id)}
            <li><PullThread {git} {detail} {thread} {onOpenFile} /></li>
          {/each}
        </ul>
      </details>
    {/if}
  </section>
{/if}
