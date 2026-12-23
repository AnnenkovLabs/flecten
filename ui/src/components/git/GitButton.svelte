<script lang="ts">
  import type { GitStatus } from "../../../../shared/git";
  import { blockedText, runningLabel } from "../../lib/git/actions";
  import { nextStep } from "../../lib/git/next-step";
  import { branchSummary, pullState, TONE_COLOR } from "../../lib/git/presentation";
  import type { GitRunning } from "../../lib/git/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import Spinner from "./Spinner.svelte";

  interface Props {
    status: GitStatus;
    running: GitRunning | null;
    expanded: boolean;
    chevron?: HTMLButtonElement | undefined;
    onMain: () => void;
    onToggle: () => void;
  }

  let { status, running, expanded, chevron = $bindable(), onMain, onToggle }: Props = $props();

  const next = $derived(nextStep(status));
  const pull = $derived(next.kind === "pull" && status.pull ? status.pull : null);
  const mark = $derived(pull ? pullState(pull) : null);
  const label = $derived.by(() => {
    if (running) return runningLabel(running);
    if (next.kind === "commit") return t("Commit");
    if (next.kind === "blocked")
      return next.reason === "conflicts" ? t("Conflicts") : t("Needs attention");
    if (next.kind === "pull") return t("Open pull request #{0}", [pull?.number ?? ""]);
    if (next.kind === "none") return t("Branch is up to date");
    if (next.action === "push") return t("Push");
    if (next.action === "update") return t("Update");
    if (next.action === "init") return t("Start Git here");
    return t("Create pull request");
  });
  /** The tab next to it already names the pull request, and an up-to-date branch needs no words. */
  const wordless = $derived(!running && (next.kind === "pull" || next.kind === "none"));
  const tip = $derived.by(() => {
    if (running) return running.line || label;
    if (next.kind === "blocked") return blockedText(next.reason);
    if (pull && mark) return `${mark.label}: ${pull.title}`;
    return [status.branch ?? label, branchSummary(status)].filter(Boolean).join("  ");
  });
</script>

<span class="git-split">
  <button class="git-main" type="button" data-tooltip={tip} aria-live="polite" onclick={onMain}>
    {#if running}
      <Spinner />
    {:else if mark}
      <span class="git-mark" style:color={TONE_COLOR[mark.tone]}><Icon name={mark.icon} size={14} /></span>
    {:else if wordless}
      <Icon name="branch" size={14} />
    {/if}
    <span class:sr-only={wordless}>{label}</span>
    {#if mark}<span class="sr-only">{mark.label}</span>{/if}
  </button>
  {#if status.repository}
    <button
      class="git-chevron"
      type="button"
      bind:this={chevron}
      aria-label={t("Git actions")}
      aria-haspopup="menu"
      aria-expanded={expanded}
      onclick={onToggle}
    >
      <Icon name="chevron-down" size={12} />
    </button>
  {/if}
</span>

<style>
  .git-split {
    display: inline-flex;
    flex: none;
    height: var(--control-sm-h);
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 500;
  }

  .git-main,
  .git-chevron {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 100%;
    border-radius: calc(7px * var(--round));
    color: inherit;
    white-space: nowrap;
    transition: background-color var(--t-touch) var(--ease);
  }

  .git-main {
    padding: 0 6px 0 10px;
    font-variant-numeric: tabular-nums;
  }

  .git-main:not(:last-child) {
    border-radius: calc(7px * var(--round)) 0 0 calc(7px * var(--round));
  }

  .git-chevron {
    width: 22px;
    border-radius: 0 calc(7px * var(--round)) calc(7px * var(--round)) 0;
    color: var(--muted);
  }

  .git-main:hover,
  .git-chevron:hover,
  .git-chevron[aria-expanded="true"] {
    background: var(--raised);
    color: var(--text);
  }

  .git-main:focus-visible,
  .git-chevron:focus-visible {
    outline-offset: -2px;
  }

  .git-mark {
    display: inline-flex;
  }

  @media (prefers-reduced-motion: reduce) {
    .git-main,
    .git-chevron {
      transition: none;
    }
  }
</style>
