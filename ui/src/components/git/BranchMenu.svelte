<script lang="ts">
  import { onMount } from "svelte";
  import type { GitBranch } from "../../../../shared/git";
  import type { GitStore } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { relativeTime } from "../../lib/ui-polish";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import Spinner from "./Spinner.svelte";
  import "./git-menu.css";

  interface Props {
    git: GitStore;
    anchor: HTMLElement;
    /** Opened to name a new branch, not to look for one. */
    creating?: boolean;
    onClose: () => void;
  }

  let { git, anchor, creating = false, onClose }: Props = $props();

  let filter = $state("");
  let branches = $state<GitBranch[] | null>(null);
  let error = $state("");
  let switching = $state("");
  let body = $state<HTMLDivElement>();

  const name = $derived(filter.trim());
  const exists = $derived(branches?.some((branch) => branch.name === name) ?? false);
  const shown = $derived(
    creating && !name
      ? []
      : (branches ?? []).filter((branch) => branch.name.toLowerCase().includes(name.toLowerCase())),
  );

  onMount(() => {
    git.branches().then(
      (list) => (branches = list),
      (reason) => (error = reason instanceof Error ? reason.message : String(reason)),
    );
  });

  async function choose(branch: string, create = false): Promise<void> {
    if (switching || git.running) return;
    switching = branch;
    error = "";
    try {
      await git.switchBranch(branch, create);
      close();
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      switching = "";
    }
  }

  function close(): void {
    onClose();
    anchor.focus({ preventScroll: true });
  }

  function focusFilter(node: HTMLInputElement): void {
    // The popover is shown after its content mounts.
    requestAnimationFrame(() => node.focus({ preventScroll: true }));
  }

  function keydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    const rows = [...(body?.querySelectorAll<HTMLButtonElement>("button.git-row:enabled") ?? [])];
    const input = body?.querySelector("input");
    if (event.key === "Enter" && event.target === input) {
      event.preventDefault();
      rows[0]?.click();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const stops = input ? [input, ...rows] : rows;
    const index = stops.indexOf(document.activeElement as HTMLInputElement);
    const step = event.key === "ArrowDown" ? 1 : -1;
    stops[(index + step + stops.length) % stops.length]?.focus();
  }
</script>

<FloatingMenu {anchor} label={t("Branches")} width={320} maxHeight={420} preferred="below" {onClose} onkeydown={keydown}>
  <div class="git-branches" bind:this={body}>
    <input
      type="text"
      bind:value={filter}
      placeholder={creating ? t("Name of the new branch") : t("Find or create a branch")}
      aria-label={creating ? t("Name of the new branch") : t("Find or create a branch")}
      spellcheck="false"
      autocomplete="off"
      use:focusFilter
    />
    {#if error}<p class="git-note is-error" role="alert">{error}</p>{/if}
    {#if creating && exists}<p class="git-note">{t("A branch with this name already exists")}</p>{/if}
    <div class="git-menu git-list">
      {#if name && branches && !exists}
        <button class="git-row" type="button" disabled={switching !== "" || git.running !== null} onclick={() => choose(name, true)}>
          {#if switching === name}<Spinner />{:else}<Icon name="plus" size={14} />{/if}
          <span class="git-row-text">{t("Create branch {0}", [name])}</span>
        </button>
      {/if}
      {#each shown as branch (`${branch.remote}:${branch.name}`)}
        <button
          class="git-row"
          type="button"
          aria-current={branch.current ? "true" : undefined}
          disabled={branch.worktree !== undefined && !branch.current || switching !== "" || git.running !== null}
          onclick={() => (branch.current ? close() : choose(branch.name))}
        >
          {#if switching === branch.name}
            <Spinner />
          {:else}
            <Icon name={branch.current ? "check" : "branch"} size={14} />
          {/if}
          <span class="git-row-text">
            <span class="git-name">{branch.name}</span>
            {#if branch.worktree && !branch.current}
              <span class="git-row-note">{t("Checked out in {0}", [branch.worktree])}</span>
            {/if}
          </span>
          {#if branch.default}<span class="git-row-note">{t("default")}</span>{/if}
          {#if branch.remote}<span class="git-row-note">{t("remote")}</span>{/if}
          <span class="git-row-note git-age">{relativeTime(branch.updatedAt)}</span>
        </button>
      {/each}
      {#if !branches && !error}
        <p class="git-note"><Spinner /> {t("Loading branches")}</p>
      {:else if branches && !shown.length && !name && !creating}
        <p class="git-note">{t("No branches yet")}</p>
      {/if}
    </div>
  </div>
</FloatingMenu>

<style>
  .git-branches {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  input {
    min-height: max(32px, var(--control-h));
    flex: none;
    margin: 5px 5px 0;
    padding: 0 8px;
    border: 0;
    border-radius: calc(7px * var(--round));
    background: var(--raised);
    color: var(--text);
    font-size: 13px;
  }

  input:hover {
    background: var(--raised-hover);
  }

  input:focus-visible {
    outline-offset: -2px;
  }

  .git-list {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .git-name {
    overflow: hidden;
    font-family: var(--mono);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .git-age {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
</style>
