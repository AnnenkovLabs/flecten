<script lang="ts">
  import { getContext } from "svelte";
  import { type CommitDraft, type CommitOutcome, runGit } from "../../lib/git/actions";
  import { nextStep } from "../../lib/git/next-step";
  import { type GitStore, gitKey } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { themeState } from "../../lib/theme.svelte";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
  import BranchMenu from "./BranchMenu.svelte";
  import CommitDialog from "./CommitDialog.svelte";
  import GitButton from "./GitButton.svelte";
  import GitMenu from "./GitMenu.svelte";
  import PullPicker from "./PullPicker.svelte";

  const git = getContext<GitStore | undefined>(gitKey);
  const status = $derived(git?.status ?? null);
  const repo = $derived(status?.repository ? status : null);

  let menu = $state<"branch" | "new-branch" | "actions" | null>(null);
  /** Outlives the menu, which still gives the focus back while it closes. */
  let anchor = $state.raw<HTMLElement | null>(null);
  let dialog = $state<"commit" | "pulls" | "from-default" | null>(null);
  let draft = $state<CommitDraft>({
    cwd: "",
    message: "",
    excluded: [],
    outcome: "commit",
    newBranch: false,
    asDraft: false,
  });
  let chevron = $state<HTMLButtonElement>();

  const cwd = $derived(status?.cwd);
  $effect(() => {
    // A menu or window opened for one folder must not act on another.
    void cwd;
    menu = null;
    dialog = null;
  });

  function openCommit(outcome: CommitOutcome): void {
    if (!status) return;
    if (draft.cwd !== status.cwd)
      draft = { cwd: status.cwd, message: "", excluded: [], outcome, newBranch: false, asDraft: false };
    draft.outcome = outcome;
    dialog = "commit";
  }

  async function commit(input: Parameters<GitStore["run"]>[0]): Promise<void> {
    dialog = null;
    if (git && (await runGit(git, input))) draft.cwd = "";
  }

  function main(): void {
    if (!git || !status) return;
    const next = nextStep(status);
    if (git.running) openActions();
    else if (next.kind === "run") void runGit(git, { action: next.action });
    else if (next.kind === "commit") openCommit(next.action);
    else if (next.kind === "pull" && status.pull) git.openPull(status.pull.number);
    else openActions();
  }

  function show(kind: NonNullable<typeof menu>, from: HTMLElement): void {
    anchor = from;
    menu = kind;
  }

  function openActions(): void {
    if (chevron) show("actions", chevron);
  }
</script>

{#if themeState.current === "flexure" && repo?.branch}
  <button class="git-branch" type="button" aria-haspopup="menu" aria-expanded={menu === "branch"} data-tooltip={t("Branches")}
    onclick={(event) => (menu === "branch" ? (menu = null) : show("branch", event.currentTarget))}>
    <Icon name="branch" size={15} /><span>{repo.branch}</span>
  </button>
{/if}
{#if git && status}
  <GitButton
    {status}
    running={git.running}
    expanded={menu === "actions"}
    bind:chevron
    onMain={main}
    onToggle={() => (menu === "actions" ? (menu = null) : openActions())}
  />
{/if}

{#if git && repo && anchor && menu === "actions"}
  <GitMenu
    {git}
    status={repo}
    {anchor}
    onClose={() => (menu = null)}
    onCommit={openCommit}
    onBranch={() => chevron && show("branch", chevron)}
    onNewBranch={() => chevron && show("new-branch", chevron)}
    onPulls={() => (dialog = "pulls")}
    onFromDefault={() => (dialog = "from-default")}
  />
{:else if git && repo && anchor && (menu === "branch" || menu === "new-branch")}
  <BranchMenu {git} {anchor} creating={menu === "new-branch"} onClose={() => (menu = null)} />
{/if}

{#if git && repo && dialog === "commit"}
  <CommitDialog status={repo} bind:draft onSubmit={commit} onClose={() => (dialog = null)} />
{:else if git && repo && dialog === "pulls"}
  <PullPicker {git} status={repo} onClose={() => (dialog = null)} />
{:else if git && repo && dialog === "from-default"}
  <Dialog
    title={t("Create pull request")}
    description={t("Flecten puts your commits on a new branch, pushes it and opens a pull request into {0}.", [repo.defaultBranch ?? ""])}
    onDismiss={() => (dialog = null)}
  >
    {#snippet actions()}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => (dialog = null)}>{t("Cancel")}</button>
      <button
        class="st-btn st-btn--primary"
        type="button"
        disabled={git.running !== null}
        onclick={() => {
          dialog = null;
          void runGit(git, { action: "open_pull", newBranch: true });
        }}
      >{t("Create pull request")}</button>
    {/snippet}
  </Dialog>
{/if}
