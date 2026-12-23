<script lang="ts">
  import type { PullAct, PullDetail } from "../../../../shared/git";
  import { openExternal } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { attempt } from "../../lib/git/attempt";
  import { pullState, TONE_COLOR } from "../../lib/git/presentation";
  import type { GitStore } from "../../lib/git/store.svelte";
  import { absoluteTime, relativeTime } from "../../lib/ui-polish";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import Spinner from "./Spinner.svelte";

  let { git, detail, sessionId }: { git: GitStore; detail: PullDetail; sessionId: string } = $props();

  const pull = $derived(detail.pull);
  const mark = $derived(pullState(pull));
  const link = $derived(git.linked(sessionId).find((item) => item.pull.number === pull.number));
  const open = $derived(pull.state === "open");
  let refreshing = $state(false);
  let switching = $state(false);
  let menuOpen = $state(false);
  let trigger = $state<HTMLButtonElement | null>(null);

  type Simple = Extract<PullAct["operation"], "ready" | "draft" | "close" | "reopen" | "update_branch">;
  const items = $derived.by(() => {
    if (!detail.canWrite || pull.state === "merged") return [];
    const list: { operation: Simple; label: string }[] = [];
    if (!open) return [{ operation: "reopen" as const, label: t("Reopen pull request") }];
    list.push(
      pull.draft
        ? { operation: "ready", label: t("Mark as ready") }
        : { operation: "draft", label: t("Convert to draft") },
      { operation: "update_branch", label: t("Update the branch") },
      { operation: "close", label: t("Close pull request") },
    );
    return list;
  });

  function close(): void {
    menuOpen = false;
    trigger?.focus({ preventScroll: true });
  }

  async function refresh(): Promise<void> {
    refreshing = true;
    await git.showPull(pull.number);
    refreshing = false;
  }

  function act(operation: Simple): void {
    close();
    void attempt(() => git.act({ number: pull.number, operation }));
  }

  async function remove(): Promise<void> {
    close();
    if (await attempt(() => git.setLinked(pull.number, false))) await git.showPull(null);
  }

  async function watch(watching: boolean, input: HTMLInputElement): Promise<void> {
    switching = true;
    if (!(await attempt(() => git.watch(pull.number, watching)))) input.checked = !watching;
    switching = false;
  }
</script>

<section class="pr-section">
  <div class="pr-row">
    <span class="pr-mark" style:color={TONE_COLOR[mark.tone]}><Icon name={mark.icon} size={14} /></span>
    <span class="pr-grow">{mark.label}</span>
    {#if git.acting === "ready" || git.acting === "draft" || git.acting === "close" || git.acting === "reopen" || git.acting === "update_branch"}<Spinner />{/if}
    <button class="st-icon-btn" type="button" aria-label={t("Refresh")} aria-busy={refreshing} disabled={refreshing} data-tooltip={t("Refresh")} onclick={refresh}>
      {#if refreshing}<Spinner />{:else}<Icon name="refresh" size={15} />{/if}
    </button>
    <button class="st-icon-btn" type="button" aria-label={t("Open in browser")} data-tooltip={t("Open in browser")} onclick={() => void attempt(() => openExternal(pull.url))}>
      <Icon name="arrow-up-right" size={15} />
    </button>
    {#if items.length || link}
      <button bind:this={trigger} class="st-icon-btn" type="button" aria-label={t("Pull request actions")} aria-haspopup="menu" aria-expanded={menuOpen} data-tooltip={menuOpen ? undefined : t("Actions")} disabled={git.acting !== null} onclick={() => (menuOpen = !menuOpen)}>
        <Icon name="more" size={16} />
      </button>
    {/if}
  </div>
  {#if menuOpen}
    <FloatingMenu role="menu" anchor={trigger} label={t("Pull request actions")} width={228} preferred="below" align="end" onClose={() => (menuOpen = false)}>
      <div class="menu">
        {#each items as item (item.operation)}
          <button type="button" role="menuitem" tabindex="-1" onclick={() => act(item.operation)}>{item.label}</button>
        {/each}
        {#if link}
          <button type="button" role="menuitem" tabindex="-1" onclick={remove}>{t("Remove from this chat")}</button>
        {/if}
      </div>
    </FloatingMenu>
  {/if}
  <h2 data-tooltip={pull.title}>{pull.title}</h2>
  <p class="pr-muted facts">
    <span>{pull.repo} #{pull.number}</span><span>{pull.author}</span>
    <span class="pr-mono">{pull.head} → {pull.base}</span>
    <span><span class="add">+{pull.insertions}</span> <span class="del">−{pull.deletions}</span></span>
  </p>

  {#if open && sessionId}
    <label class="st-switch watch">
      <span class="st-switch-copy">
        <strong>{t("Flecten watches this pull request")}</strong>
        <span>{t("It wakes this chat when checks finish, a reviewer writes or a conflict appears.")}</span>
      </span>
      <input type="checkbox" role="switch" checked={link?.watching ?? false} disabled={switching} onchange={(event) => void watch(event.currentTarget.checked, event.currentTarget)} />
      <span class="st-switch-track" aria-hidden="true"></span>
    </label>
    {#if link?.news}
      <div class="pr-muted">
        <span data-tooltip={absoluteTime(link.news.at)}>{relativeTime(link.news.at)}</span>
        {#each link.news.items as item, index (index)}<div>{item}</div>{/each}
      </div>
    {/if}
  {/if}
</section>

<style>
  h2 {
    display: -webkit-box;
    margin: 4px 0;
    overflow: hidden;
    color: var(--text);
    font-size: 16px;
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .facts { display: flex; flex-wrap: wrap; column-gap: 6px; }
  .facts > span:not(:last-child)::after { content: "·"; margin-inline-start: 6px; }
  .add { color: var(--add); }
  .del { color: var(--del); }
  .watch { margin-top: 12px; }
  .menu { padding: 5px; }
  .menu button {
    display: block;
    width: 100%;
    min-height: var(--control-h);
    padding: 6px 8px;
    border-radius: calc(6px * var(--round));
    color: var(--text-body);
    font-size: 13px;
    text-align: start;
  }
  .menu button:hover, .menu button:focus-visible { background: var(--raised-hover); color: var(--text); }
  .menu button:focus-visible { outline-offset: -2px; }
</style>
