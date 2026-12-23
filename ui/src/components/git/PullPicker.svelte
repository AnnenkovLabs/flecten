<script lang="ts">
  import type { GitStatus, Pull } from "../../../../shared/git";
  import { parsePull } from "../../lib/git/actions";
  import type { GitStore } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { toast } from "../../lib/toast.svelte";
  import Dialog from "../Dialog.svelte";
  import PickerRow from "./PickerRow.svelte";
  import Spinner from "./Spinner.svelte";

  let { git, status, onClose }: { git: GitStore; status: GitStatus; onClose: () => void } = $props();
  const id = $props.id();

  type Involvement = Parameters<GitStore["listPulls"]>[0];
  let query = $state("");
  let involvement = $state<Involvement>("all");
  let pulls = $state<Pull[] | null>(null);
  let error = $state("");
  let busy = $state<{ number: number; worktree: boolean } | null>(null);

  const filters: { value: Involvement; label: () => string }[] = [
    { value: "all", label: () => t("All") },
    { value: "authored", label: () => t("Mine") },
    { value: "reviewing", label: () => t("Waiting for my review") },
  ];
  const parsed = $derived(
    parsePull(
      query,
      [status.remote?.repo, status.pull?.repo, ...(pulls ?? []).map((pull) => pull.repo)].filter(
        (repo) => repo !== undefined,
      ),
    ),
  );
  /** A number or address names one pull request; anything else is a search. */
  const search = $derived(parsed === null ? query.trim() : "");
  const rows = $derived(
    typeof parsed === "number"
      ? [{ number: parsed, pull: pulls?.find((pull) => pull.number === parsed) }]
      : parsed === "other"
        ? []
        : (pulls ?? []).map((pull) => ({ number: pull.number, pull })),
  );

  $effect(() => {
    const filter = involvement;
    const text = search;
    let current = true;
    pulls = null;
    error = "";
    const timer = setTimeout(() => {
      git.listPulls(filter, text).then(
        (list) => {
          if (current) pulls = list;
        },
        (reason) => {
          if (current) error = reason instanceof Error ? reason.message : String(reason);
        },
      );
    }, text ? 250 : 0);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });

  function show(number: number): void {
    onClose();
    git.openPull(number);
  }

  async function checkout(number: number, worktree: boolean): Promise<void> {
    if (busy) return;
    busy = { number, worktree };
    error = "";
    try {
      await git.checkout(number, worktree);
      onClose();
      toast.show(
        worktree
          ? t("Pull request #{0} is open in its own copy", [number])
          : t("This folder is now on pull request #{0}", [number]),
      );
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = null;
    }
  }

  function focusSearch(node: HTMLInputElement): void {
    queueMicrotask(() => node.focus({ preventScroll: true }));
  }
</script>

<Dialog title={t("Pull requests")} onDismiss={onClose}>
  <input
    class="git-search"
    type="search"
    bind:value={query}
    placeholder={t("Search, #42 or a pull request link")}
    aria-label={t("Search, #42 or a pull request link")}
    spellcheck="false"
    autocomplete="off"
    use:focusSearch
    onkeydown={(event) => {
      if (event.key === "Enter" && typeof parsed === "number") show(parsed);
    }}
  />
  <fieldset>
    <legend class="sr-only">{t("Filter pull requests")}</legend>
    {#each filters as filter (filter.value)}
      <label>
        <input type="radio" name={`${id}-involvement`} value={filter.value} bind:group={involvement} />
        <span>{filter.label()}</span>
      </label>
    {/each}
  </fieldset>

  {#if error}<p class="git-note is-error" role="alert">{error}</p>{/if}
  <ul aria-busy={!pulls && !error}>
    {#each rows as row (row.number)}
      <PickerRow
        number={row.number}
        pull={row.pull}
        busy={busy?.number === row.number ? busy : null}
        disabled={busy !== null || git.running !== null}
        onShow={show}
        onCheckout={checkout}
      />
    {/each}
  </ul>
  {#if parsed === "other"}
    <p class="git-note">{t("That link belongs to another repository")}</p>
  {:else if !rows.length && !error}
    <p class="git-note">
      {#if pulls}{t("No pull requests match")}{:else}<Spinner /> {t("Loading pull requests")}{/if}
    </p>
  {/if}

  {#snippet actions()}
    <button class="st-btn st-btn--quiet" type="button" onclick={onClose}>{t("Close")}</button>
  {/snippet}
</Dialog>

<style>
  .git-search {
    width: 100%;
    height: var(--control-h);
    padding: 0 10px;
    border: 0;
    border-radius: calc(7px * var(--round));
    background: var(--raised);
    color: var(--text);
    font-size: 13px;
  }

  .git-search:hover {
    background: var(--raised-hover);
  }

  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  label {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: var(--control-sm-h);
    padding: 0 10px;
    border-radius: calc(7px * var(--round));
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  label input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
  }

  label:has(input:checked) {
    background: var(--raised);
    color: var(--text);
  }

  label:has(input:focus-visible) {
    outline: 2px solid var(--primary);
    outline-offset: -2px;
  }

  ul {
    max-height: min(360px, 45dvh);
    margin: 0;
    padding: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    list-style: none;
  }

  .git-note {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }

  .git-note.is-error {
    color: var(--error);
    overflow-wrap: anywhere;
  }

  @media (prefers-reduced-motion: reduce) {
    label {
      transition: none;
    }
  }
</style>
