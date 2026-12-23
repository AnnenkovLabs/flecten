<script lang="ts">
  import type { PullCheck, PullDetail } from "../../../../shared/git";
  import { formatDuration } from "../../lib/agent";
  import { openExternal } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { attempt } from "../../lib/git/attempt";
  import { checksPrompt } from "../../lib/git/fix-prompts";
  import { type GitMark, TONE_COLOR } from "../../lib/git/presentation";
  import type { GitStore } from "../../lib/git/store.svelte";
  import Icon from "../Icon.svelte";
  import Spinner from "./Spinner.svelte";

  let { git, detail }: { git: GitStore; detail: PullDetail } = $props();

  const MARKS = $derived<Record<PullCheck["state"], GitMark>>({
    failed: { icon: "x", tone: "danger", label: t("Failed") },
    action_required: { icon: "info", tone: "warning", label: t("Needs action") },
    pending: { icon: "clock", tone: "warning", label: t("Running") },
    passed: { icon: "check", tone: "success", label: t("Passed") },
    skipped: { icon: "circle", tone: "muted", label: t("Skipped") },
  });
  const of = (...states: PullCheck["state"][]) =>
    states.flatMap((state) => detail.checks.filter((check) => check.state === state));
  const visible = $derived(of("failed", "action_required", "pending"));
  const quiet = $derived(of("passed", "skipped"));
  const summary = $derived(
    (
      [
        ["failed", "{0} failed"],
        ["action_required", "{0} need action"],
        ["pending", "{0} running"],
        ["passed", "{0} passed"],
        ["skipped", "{0} skipped"],
      ] as const
    )
      .map(([state, key]) => [of(state).length, key] as const)
      .filter(([count]) => count > 0)
      .map(([count, key]) => t(key, [count]))
      .join(", "),
  );
  let rerunning = $state<string | null>(null);

  function duration(check: PullCheck): string {
    if (!check.startedAt || !check.finishedAt) return "";
    return formatDuration(Date.parse(check.finishedAt) - Date.parse(check.startedAt));
  }

  async function rerun(check: PullCheck): Promise<void> {
    rerunning = check.id;
    await attempt(() => git.act({ number: detail.pull.number, operation: "rerun", check: check.id }));
    rerunning = null;
  }
</script>

{#snippet row(check: PullCheck)}
  {@const mark = MARKS[check.state]}
  <li>
    <div class="pr-row check">
      <span class="pr-mark" style:color={TONE_COLOR[mark.tone]}><Icon name={mark.icon} size={14} /></span>
      <span class="pr-grow name" data-tooltip={check.description || check.name}>{check.name}<span class="sr-only">, {mark.label}</span></span>
      {#if check.required}<span class="pr-muted">{t("required")}</span>{/if}
      <span class="pr-muted">{duration(check)}</span>
      {#if check.state === "failed" && detail.pull.state === "open"}
        <button class="st-btn st-btn--sm st-btn--quiet" type="button" onclick={() => git.draft(checksPrompt(detail.pull, [check]))}>{t("Fix")}</button>
        {#if detail.canWrite}
          <button class="st-btn st-btn--sm st-btn--quiet" type="button" aria-busy={rerunning === check.id} disabled={git.acting !== null} onclick={() => rerun(check)}>
            {#if rerunning === check.id}<Spinner />{/if}{t("Run again")}
          </button>
        {/if}
      {/if}
      {#if check.url}
        {@const url = check.url}
        <button class="st-icon-btn" type="button" aria-label={t("Open {0} in browser", [check.name])} data-tooltip={t("Open in browser")} onclick={() => void attempt(() => openExternal(url))}>
          <Icon name="arrow-up-right" size={14} />
        </button>
      {/if}
    </div>
  </li>
{/snippet}

{#if detail.checks.length}
  <section class="pr-section">
    <h3>{t("Checks")}</h3>
    <p class="pr-muted">{summary}</p>
    <ul class="pr-list">
      {#each visible as check (check.id)}{@render row(check)}{/each}
    </ul>
    {#if quiet.length}
      <details>
        <summary>{t("Passed and skipped: {0}", [quiet.length])}</summary>
        <ul class="pr-list">
          {#each quiet as check (check.id)}{@render row(check)}{/each}
        </ul>
      </details>
    {/if}
  </section>
{/if}

<style>
  .check { min-height: var(--control-h); padding-block: 2px; }
  .name { min-width: min(140px, 100%); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
