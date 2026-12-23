<script lang="ts">
  import type { Pull } from "../../../../shared/git";
  import { checksState, pullState, TONE_COLOR } from "../../lib/git/presentation";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import Spinner from "./Spinner.svelte";

  interface Props {
    number: number;
    /** Missing when only the number is known. */
    pull: Pull | undefined;
    busy: { worktree: boolean } | null;
    disabled: boolean;
    onShow: (number: number) => void;
    onCheckout: (number: number, worktree: boolean) => void;
  }

  let { number, pull, busy, disabled, onShow, onCheckout }: Props = $props();

  const state = $derived(pull ? pullState(pull) : null);
  const checks = $derived(pull ? checksState(pull) : null);
</script>

<li>
  <button class="git-pull" type="button" onclick={() => onShow(number)}>
    <span class="git-pull-icon" style:color={state ? TONE_COLOR[state.tone] : "var(--muted)"}>
      <Icon name={state?.icon ?? "pull"} size={15} />
    </span>
    <span class="git-pull-text">
      <span class="git-pull-title">{pull?.title ?? t("Pull request #{0}", [number])}</span>
      {#if pull && state && checks}
        <span class="git-pull-meta">
          <span class="git-pull-author">{pull.author}</span>
          <span>#{number}</span>
          <span>{state.label}</span>
          <span style:color={TONE_COLOR[checks.tone]}>{checks.label}</span>
        </span>
      {/if}
    </span>
  </button>
  <span class="git-pull-actions">
    <button class="st-btn st-btn--sm st-btn--quiet" type="button" {disabled} onclick={() => onCheckout(number, false)}>
      {#if busy && !busy.worktree}<Spinner />{/if}{t("Open here")}
    </button>
    <button class="st-btn st-btn--sm" type="button" {disabled} onclick={() => onCheckout(number, true)}>
      {#if busy?.worktree}<Spinner />{/if}{t("In its own copy")}
    </button>
  </span>
</li>

<style>
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 2px 8px;
    padding-block: 4px;
  }

  .git-pull {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    flex: 1 1 100%;
    min-width: 0;
    min-height: var(--control-h);
    padding: 5px 6px;
    border-radius: calc(6px * var(--round));
    text-align: start;
    transition: background-color var(--t-touch) var(--ease);
  }

  .git-pull:hover {
    background: var(--raised);
  }

  .git-pull:focus-visible {
    outline-offset: -2px;
  }

  .git-pull-icon {
    display: inline-flex;
    margin-top: 2px;
  }

  .git-pull-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .git-pull-title {
    overflow: hidden;
    color: var(--text);
    font-size: 13px;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .git-pull-meta {
    display: flex;
    flex-wrap: wrap;
    column-gap: 10px;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }

  .git-pull-author {
    color: var(--text-2);
  }

  .git-pull-actions {
    display: flex;
    gap: 6px;
  }

  @media (prefers-reduced-motion: reduce) {
    .git-pull {
      transition: none;
    }
  }
</style>
