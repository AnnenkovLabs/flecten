<script lang="ts">
  import type { GitStatus } from "../../../../shared/git";
  import { openExternal } from "../../lib/desktop";
  import { branchSummary } from "../../lib/git/presentation";
  import {
    accessReason,
    blockedText,
    type CommitOutcome,
    commitReason,
    createPullReason,
    fixRequest,
    pushReason,
    runGit,
    sortOutRequest,
    updateReason,
  } from "../../lib/git/actions";
  import { nextStep, onDefaultBranch } from "../../lib/git/next-step";
  import type { GitStore } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { toast } from "../../lib/toast.svelte";
  import type { IconName } from "../../lib/types";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import "./git-menu.css";

  interface Props {
    git: GitStore;
    status: GitStatus;
    anchor: HTMLElement;
    onClose: () => void;
    onCommit: (outcome: CommitOutcome) => void;
    onBranch: () => void;
    onNewBranch: () => void;
    onPulls: () => void;
    onFromDefault: () => void;
  }

  let { git, status, anchor, onClose, onCommit, onBranch, onNewBranch, onPulls, onFromDefault }: Props = $props();

  const next = $derived(nextStep(status));
  const busy = $derived(git.running ? t("Wait for the current step to finish") : null);
  const open = $derived(status.pull?.state === "open" ? status.pull : null);
  const createReason = $derived(createPullReason(status));
  /** A finished pull request is still worth a look when there is nothing new to propose. */
  const shown = $derived(open ?? (createReason ? status.pull : null));

  function pick(run: () => void): void {
    onClose();
    anchor.focus({ preventScroll: true });
    run();
  }

  function createPull(): void {
    if (status.files.length) onCommit("commit_push_pull");
    else if (onDefaultBranch(status)) onFromDefault();
    else void runGit(git, { action: "open_pull" });
  }

  function browse(): void {
    if (!status.remote) return;
    void openExternal(`https://${status.remote.host}/${status.remote.repo}`).catch((error) =>
      toast.error(error instanceof Error ? error.message : String(error)),
    );
  }
</script>

{#snippet row(icon: IconName, label: string, reason: string | null, run: () => void)}
  <button
    class="git-row"
    type="button"
    role="menuitem"
    tabindex="-1"
    aria-disabled={reason !== null}
    onclick={() => reason === null && pick(run)}
  >
    <Icon name={icon} size={15} />
    <span class="git-row-text">
      <span>{label}</span>
      {#if reason}<span class="git-row-note">{reason}</span>{/if}
    </span>
  </button>
{/snippet}

<FloatingMenu role="menu" {anchor} label={t("Git actions")} width={304} maxHeight={520} preferred="below" align="end" {onClose}>
  <div class="git-menu">
    <button class="git-row" type="button" role="menuitem" tabindex="-1" onclick={() => pick(onBranch)}>
      <Icon name="branch" size={15} />
      <span class="git-row-text">
        <span class="git-branch">{status.branch ?? t("No branch")}</span>
        {#if status.sandbox}<span class="git-row-note">{t("This chat works in its own copy: {0}", [status.sandbox.path])}</span>{/if}
      </span>
      <span class="git-row-note git-counts">{branchSummary(status)}</span>
    </button>
    <hr class="git-sep" />
    {#if git.error && !git.running}
      <p class="git-note is-error git-error">{git.error}</p>
      {@render row("spark", t("Ask Flecten to fix it"), null, () => git.draft(fixRequest(git.error)))}
      <hr class="git-sep" />
    {/if}
    {#if next.kind === "blocked"}
      <p class="git-note">{blockedText(next.reason)}</p>
      {@render row("spark", t("Ask Flecten to sort it out"), null, () => git.draft(sortOutRequest(next.reason)))}
      <hr class="git-sep" />
    {/if}
    {#if git.running}
      {@render row("stop", t("Stop this step"), null, () => void git.cancel())}
      <hr class="git-sep" />
    {/if}
    {@render row("check", t("Commit…"), busy ?? commitReason(status), () =>
      onCommit(next.kind === "commit" ? next.action : "commit"))}
    {@render row("arrow-up", t("Push"), busy ?? pushReason(status), () => void runGit(git, { action: "push" }))}
    {@render row("arrow-down", t("Update"), busy ?? updateReason(status), () => void runGit(git, { action: "update" }))}
    {#if shown}
      {@render row("pull", t("Open pull request #{0}", [shown.number]), null, () => git.openPull(shown.number))}
    {:else}
      {@render row("pull", t("Create pull request"), busy ?? createReason, createPull)}
    {/if}
    <hr class="git-sep" />
    {@render row("branch", t("New branch…"), busy, onNewBranch)}
    {@render row("search", t("Find a pull request…"), accessReason(status.access), onPulls)}
    {@render row(
      "arrow-up-right",
      t("Open on GitHub"),
      status.remote && status.access !== "other_host" ? null : (accessReason(status.access) ?? t("This repository has no remote yet")),
      browse,
    )}
  </div>
</FloatingMenu>

<style>
  .git-branch {
    font-family: var(--mono);
    font-size: 12px;
  }

  .git-counts {
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  .git-error {
    max-height: 8lh;
    overflow-y: auto;
    white-space: pre-wrap;
  }
</style>
