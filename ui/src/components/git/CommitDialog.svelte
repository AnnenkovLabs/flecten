<script lang="ts">
  import type { GitStatus } from "../../../../shared/git";
  import {
    type CommitDraft,
    type CommitOutcome,
    commitReason,
    outcomeLabel,
    outcomeReason,
  } from "../../lib/git/actions";
  import { onDefaultBranch } from "../../lib/git/next-step";
  import type { GitStore } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Dialog from "../Dialog.svelte";
  import CommitFiles from "./CommitFiles.svelte";

  interface Props {
    status: GitStatus;
    draft: CommitDraft;
    onSubmit: (input: Parameters<GitStore["run"]>[0]) => void;
    onClose: () => void;
  }

  let { status, draft = $bindable(), onSubmit, onClose }: Props = $props();
  const id = $props.id();
  const OUTCOMES: CommitOutcome[] = ["commit", "commit_push", "commit_push_pull"];

  const onDefault = $derived(onDefaultBranch(status));
  /** A pull request from the default branch needs a branch of its own. */
  const locked = $derived(onDefault && draft.outcome === "commit_push_pull");
  const newBranch = $derived(locked || draft.newBranch);
  const chosen = $derived(status.files.filter((file) => !draft.excluded.includes(file.path)));
  const reason = $derived(
    commitReason(status) ??
      outcomeReason(status, draft.outcome, newBranch) ??
      (chosen.length ? null : t("Select at least one file")),
  );

  function submit(): void {
    if (reason !== null) return;
    const message = draft.message.trim();
    onSubmit({
      action: draft.outcome,
      ...(message ? { message } : {}),
      ...(chosen.length < status.files.length ? { paths: chosen.map((file) => file.path) } : {}),
      ...(newBranch ? { newBranch: true } : {}),
      ...(draft.outcome === "commit_push_pull" && draft.asDraft ? { draft: true } : {}),
    });
  }

  function keydown(event: KeyboardEvent): void {
    if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey) || event.isComposing) return;
    event.preventDefault();
    submit();
  }

  function focusMessage(node: HTMLTextAreaElement): void {
    queueMicrotask(() => node.focus({ preventScroll: true }));
  }
</script>

<svelte:window onkeydown={keydown} />

<Dialog title={t("Commit")} onDismiss={onClose}>
  <div class="git-where">
    <span class="git-target" data-tooltip={status.branch ?? undefined}>{status.branch}</span>
    <label class="st-switch">
      <span>{t("New branch")}</span>
      <input
        type="checkbox"
        checked={newBranch}
        disabled={locked}
        onchange={(event) => (draft.newBranch = event.currentTarget.checked)}
      />
      <span class="st-switch-track" aria-hidden="true"></span>
    </label>
  </div>
  {#if newBranch}
    <p class="git-hint">{t("The new branch gets its name from the message.")}</p>
  {:else if onDefault && draft.outcome === "commit_push"}
    <p class="git-hint">{t("This goes straight to {0}.", [status.branch ?? ""])}</p>
  {/if}

  <CommitFiles files={status.files} truncated={status.truncated} bind:excluded={draft.excluded} />

  <textarea
    rows="2"
    maxlength="10000"
    bind:value={draft.message}
    aria-label={t("Commit message")}
    placeholder={t("Leave empty and Flecten writes it from the changes")}
    use:focusMessage
  ></textarea>

  <fieldset class="git-outcomes">
    <legend class="sr-only">{t("What to do")}</legend>
    {#each OUTCOMES as outcome (outcome)}
      {@const off = outcomeReason(status, outcome, outcome === "commit_push_pull" && onDefault ? true : draft.newBranch)}
      <label class:is-off={off !== null} data-tooltip={off ?? undefined}>
        <input type="radio" name={`${id}-outcome`} value={outcome} disabled={off !== null} aria-describedby={off ? `${id}-${outcome}` : undefined} bind:group={draft.outcome} />
        <span>{outcomeLabel(outcome)}</span>
        {#if off}<span class="sr-only" id={`${id}-${outcome}`}>{off}</span>{/if}
      </label>
    {/each}
  </fieldset>

  {#if draft.outcome === "commit_push_pull"}
    <label class="git-draft"><input type="checkbox" bind:checked={draft.asDraft} />{t("Draft")}</label>
  {/if}
  {#if reason}<p class="git-hint" role="status">{reason}</p>{/if}

  {#snippet actions()}
    <button class="st-btn st-btn--quiet" type="button" onclick={onClose}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="button" aria-keyshortcuts="Control+Enter Meta+Enter" disabled={reason !== null} onclick={submit}>{outcomeLabel(draft.outcome)}</button>
  {/snippet}
</Dialog>

<style>
  .git-where {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .git-where .st-switch {
    min-height: var(--control-sm-h);
    flex: none;
    gap: 8px;
    color: var(--text-2);
    font-size: 13px;
  }

  .git-target {
    overflow: hidden;
    font-family: var(--mono);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .git-hint {
    margin: -6px 0 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
  }

  textarea {
    width: 100%;
    min-height: calc(2lh + 18px);
    max-height: calc(8lh + 18px);
    padding: 8px 10px;
    border: 0;
    border-radius: calc(7px * var(--round));
    background: var(--raised);
    color: var(--text);
    font: inherit;
    font-size: 13px;
    line-height: 1.5;
    resize: none;
    field-sizing: content;
  }

  textarea:hover {
    background: var(--raised-hover);
  }

  .git-outcomes {
    display: flex;
    gap: 2px;
    min-width: 0;
    margin: 0;
    padding: 2px;
    border: 0;
    border-radius: calc(9px * var(--round));
  }

  .git-outcomes label {
    position: relative;
    display: flex;
    flex: 1 1 auto;
    align-items: center;
    justify-content: center;
    min-height: var(--control-sm-h);
    padding: 4px 8px;
    border-radius: calc(7px * var(--round));
    color: var(--muted);
    font-size: 12px;
    font-weight: 500;
    line-height: 1.3;
    text-align: center;
    cursor: pointer;
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .git-outcomes input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
  }

  .git-outcomes label:has(input:checked) {
    background: var(--raised);
    color: var(--text);
  }

  .git-outcomes label:has(input:focus-visible) {
    outline: 2px solid var(--primary);
    outline-offset: -2px;
  }

  .git-outcomes label.is-off {
    opacity: 0.45;
    cursor: default;
  }

  .git-draft {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: var(--control-sm-h);
    color: var(--text-2);
    font-size: 13px;
    cursor: pointer;
  }

  .git-draft input {
    margin: 0;
    accent-color: var(--primary);
  }

  @media (max-width: 520px) {
    .git-outcomes {
      flex-direction: column;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .git-outcomes label {
      transition: none;
    }
  }
</style>
