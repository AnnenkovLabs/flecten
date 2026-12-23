<script lang="ts">
  import type { MergeMethod, PullDetail } from "../../../../shared/git";
  import { t } from "../../lib/i18n.svelte";
  import { attempt } from "../../lib/git/attempt";
  import type { GitStore } from "../../lib/git/store.svelte";
  import { radioKeydown } from "../../lib/settings/navigation";
  import Dialog from "../Dialog.svelte";
  import Spinner from "./Spinner.svelte";

  let { git, detail }: { git: GitStore; detail: PullDetail } = $props();

  const pull = $derived(detail.pull);
  const names = $derived<Record<MergeMethod, string>>({
    squash: t("Squash"),
    merge: t("Merge commit"),
    rebase: t("Rebase"),
  });
  let picked = $state<MergeMethod>();
  const method = $derived(picked && detail.methods.includes(picked) ? picked : detail.methods[0]);
  /** What was on screen when the person asked: the merge is refused if the head moved since. */
  let confirming = $state<{ auto: boolean; method: MergeMethod; headSha: string } | null>(null);
  let refusal = $state("");
  const blocked = $derived(pull.draft || pull.merge === "conflicting" || git.acting !== null);

  export function ask(auto: boolean): void {
    if (method) confirming = { auto, method, headSha: pull.headSha };
  }

  function question(chosen: MergeMethod): string {
    const values = [pull.number, pull.base];
    if (chosen === "squash") return t("Merge #{0} into {1} with squash?", values);
    if (chosen === "rebase") return t("Merge #{0} into {1} with rebase?", values);
    return t("Merge #{0} into {1} with a merge commit?", values);
  }

  async function merge(): Promise<void> {
    if (!confirming) return;
    const request = confirming;
    confirming = null;
    refusal = "";
    try {
      await git.act({ number: pull.number, operation: "merge", ...request });
    } catch (error) {
      refusal = error instanceof Error ? error.message : String(error);
      await git.showPull(pull.number);
    }
  }
</script>

{#if pull.state === "open" && detail.canWrite && method}
  <section class="pr-section">
    <h3>{t("Merge")}</h3>
    <div class="pr-row">
      {#if detail.methods.length > 1}
        <div class="style-switch" role="radiogroup" aria-label={t("Merge method")}>
          {#each detail.methods as value (value)}
            <button type="button" role="radio" aria-checked={method === value} tabindex={method === value ? 0 : -1} onclick={() => (picked = value)} onkeydown={radioKeydown}>{names[value]}</button>
          {/each}
        </div>
      {/if}
      <button class="st-btn" type="button" aria-busy={git.acting === "merge"} disabled={blocked} onclick={() => ask(false)}>
        {#if git.acting === "merge"}<Spinner />{/if}{t("Merge")}
      </button>
      {#if detail.autoMerge}
        <span class="pr-muted">{t("It will merge by itself when ready.")}</span>
        <button class="st-btn st-btn--sm st-btn--quiet" type="button" aria-busy={git.acting === "cancel_auto_merge"} disabled={git.acting !== null} onclick={() => void attempt(() => git.act({ number: pull.number, operation: "cancel_auto_merge" }))}>
          {#if git.acting === "cancel_auto_merge"}<Spinner />{/if}{t("Cancel auto-merge")}
        </button>
      {:else if pull.checks === "pending"}
        <button class="st-btn st-btn--quiet" type="button" disabled={blocked} onclick={() => ask(true)}>{t("Merge by itself when ready")}</button>
      {/if}
    </div>
    {#if refusal}<p class="pr-error" role="alert">{refusal}</p>{/if}
  </section>
{/if}

{#if confirming}
  <Dialog
    title={question(confirming.method)}
    {...confirming.auto ? { description: t("GitHub merges it once every requirement is met.") } : {}}
    onDismiss={() => (confirming = null)}
  >
    {#snippet actions()}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => (confirming = null)}>{t("Cancel")}</button>
      <button class="st-btn st-btn--primary" type="button" onclick={merge}>{t("Merge")}</button>
    {/snippet}
  </Dialog>
{/if}
