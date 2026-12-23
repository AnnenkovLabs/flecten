<script lang="ts">
  import type { PullDetail } from "../../../../shared/git";
  import { t } from "../../lib/i18n.svelte";
  import { attempt } from "../../lib/git/attempt";
  import { checksPrompt, conflictPrompt, reviewPrompt } from "../../lib/git/fix-prompts";
  import { pullNext } from "../../lib/git/pull-next";
  import type { GitStore } from "../../lib/git/store.svelte";
  import Spinner from "./Spinner.svelte";

  let { git, detail, onMerge }: { git: GitStore; detail: PullDetail; onMerge: () => void } = $props();

  const pull = $derived(detail.pull);
  const failed = $derived(detail.checks.filter((check) => check.state === "failed"));
  const threads = $derived(detail.threads.filter((thread) => !thread.resolved));

  interface Step {
    text: string;
    button?: string;
    run?: () => void;
    busy?: boolean;
  }

  const step = $derived.by<Step>(() => {
    const write = (button: string, run: () => void) => (detail.canWrite ? { button, run } : {});
    switch (pullNext(pull)) {
      case "merged":
        return { text: t("This pull request is merged.") };
      case "closed":
        return { text: t("This pull request is closed.") };
      case "conflict":
        return {
          text: t("The branch conflicts with {0}.", [pull.base]),
          button: t("Fix conflicts"),
          run: () => git.draft(conflictPrompt(pull)),
        };
      case "checks":
        return {
          text: t("Checks are failing."),
          button: t("Fix the checks"),
          run: () => git.draft(checksPrompt(pull, failed)),
        };
      case "review":
        return {
          text: pull.unresolved > 0 ? t("Open review threads: {0}", [pull.unresolved]) : t("A reviewer asks for changes."),
          button: t("Address the review"),
          run: () => git.draft(reviewPrompt(pull, threads, detail.reviews)),
        };
      case "behind":
        return {
          text: t("The branch is behind {0}.", [pull.base]),
          busy: git.acting === "update_branch",
          ...write(t("Update the branch"), () =>
            void attempt(() => git.act({ number: pull.number, operation: "update_branch" })),
          ),
        };
      case "draft":
        return {
          text: t("This is a draft. Mark it ready when you want it reviewed."),
          busy: git.acting === "ready",
          ...write(t("Mark as ready"), () =>
            void attempt(() => git.act({ number: pull.number, operation: "ready" })),
          ),
        };
      case "running":
        return { text: t("Checks are running. The result appears here when they finish.") };
      case "approval":
        return { text: t("A reviewer still needs to approve it.") };
      case "merge":
        return detail.canWrite
          ? { text: t("Everything is in order. It can be merged."), button: t("Merge"), run: onMerge }
          : { text: t("Everything is in order. Someone with write access can merge it.") };
      case "unknown":
        return { text: t("GitHub is still working out whether it can be merged.") };
      case "held":
        return { text: t("A rule of the repository still holds the merge.") };
    }
  });
</script>

<section class="pr-section pr-row" aria-label={t("What is next")}>
  <p class="pr-grow text">{step.text}</p>
  {#if step.button}
    <button class="st-btn st-btn--primary" type="button" aria-busy={step.busy} disabled={git.acting !== null} onclick={step.run}>
      {#if step.busy}<Spinner />{/if}{step.button}
    </button>
  {/if}
</section>

<style>
  .text { min-width: min(200px, 100%); margin: 0; color: var(--text); }
</style>
