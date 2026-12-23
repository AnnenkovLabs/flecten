<script lang="ts">
  import { getContext, untrack } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { nextStep } from "../../lib/git/next-step";
  import { pullState, TONE_COLOR } from "../../lib/git/presentation";
  import { type GitStore, gitKey } from "../../lib/git/store.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Icon from "../Icon.svelte";
  import Markdown from "../Markdown.svelte";
  import PullChecks from "./PullChecks.svelte";
  import PullHead from "./PullHead.svelte";
  import PullMerge from "./PullMerge.svelte";
  import PullNextStep from "./PullNextStep.svelte";
  import PullThreads from "./PullThreads.svelte";
  import PullTimeline from "./PullTimeline.svelte";
  import Spinner from "./Spinner.svelte";
  import "./pull.css";

  let { sessionId = "", onOpenFile }: {
    sessionId?: string;
    onOpenFile?: ((path: string, line?: number) => void) | undefined;
  } = $props();

  const git = getContext<GitStore | undefined>(gitKey);
  const detail = $derived(git?.detail);
  const linked = $derived(git?.linked(sessionId) ?? []);
  const wanted = $derived(git?.status?.pull?.number ?? git?.pullOf(sessionId)?.pull.number);
  const access = $derived(git?.status?.access);
  const canCreate = $derived.by(() => {
    if (!git?.status) return false;
    const next = nextStep(git.status);
    return next.kind === "run" && next.action === "open_pull";
  });
  const creating = $derived(git?.running?.action === "open_pull");
  let merge = $state<ReturnType<typeof PullMerge>>();
  let followed: number | null = null;
  let descriptionHeight = $state(0);
  let expanded = $state(false);
  /** About eight lines of the description. */
  const COLLAPSED = 156;

  // The pane follows the branch, else the chat, until the person picks another pull request.
  $effect(() => {
    void sessionId;
    const number = wanted;
    const shown = git?.shown;
    if (!git || number === undefined || number === shown) return;
    if (shown !== null && shown !== followed) return;
    followed = number;
    untrack(() => void git.showPull(number));
  });

  $effect(() => {
    void git?.shown;
    expanded = false;
  });

  function retry(): void {
    if (git && git.shown !== null) void git.showPull(git.shown);
  }
</script>

<div class="pr">
  {#if linked.length > 1}
    <nav class="pr-section pr-row" aria-label={t("Pull requests of this chat")}>
      {#each linked as link (link.pull.number)}
        {@const mark = pullState(link.pull)}
        <button
          class="st-btn st-btn--sm"
          class:st-btn--quiet={git?.shown !== link.pull.number}
          type="button"
          aria-pressed={git?.shown === link.pull.number}
          data-tooltip={link.pull.title}
          onclick={() => void git?.showPull(link.pull.number)}
        >
          <span class="pr-mark" style:color={TONE_COLOR[mark.tone]}><Icon name={mark.icon} size={14} /></span>
          #{link.pull.number}<span class="sr-only">, {mark.label}</span>
        </button>
      {/each}
    </nav>
  {/if}

  {#if git && detail}
    {#if git.detailError}
      <div class="pr-section pr-row" role="alert">
        <span class="pr-grow pr-error">{git.detailError}</span>
        <button class="st-btn st-btn--sm st-btn--quiet" type="button" onclick={retry}>{t("Try again")}</button>
      </div>
    {/if}
    {#key detail.pull.number}
      <PullHead {git} {detail} {sessionId} />
      <PullNextStep {git} {detail} onMerge={() => merge?.ask(false)} />
      <PullChecks {git} {detail} />
      <PullThreads {git} {detail} {onOpenFile} />
      <PullTimeline {git} {detail} />
      {#if detail.body.trim()}
        <section class="pr-section">
          <h3>{t("Description")}</h3>
          <div class="description" class:is-clipped={!expanded && descriptionHeight > COLLAPSED} style:max-height={expanded ? undefined : `${COLLAPSED}px`}>
            <div bind:clientHeight={descriptionHeight}><Markdown text={detail.body} repository={git.repository} /></div>
          </div>
          {#if descriptionHeight > COLLAPSED}
            <button class="st-btn st-btn--sm st-btn--quiet more" type="button" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
              {expanded ? t("Show less") : t("Show more")}
            </button>
          {/if}
        </section>
      {/if}
      <PullMerge bind:this={merge} {git} {detail} />
      {#if detail.truncated}
        <p class="pr-section pr-muted">{t("GitHub has more than is shown here. Open it in the browser to see everything.")}</p>
      {/if}
    {/key}
  {:else if git?.detailError}
    <div class="pr-empty" role="alert">
      <p class="pr-error">{git.detailError}</p>
      <button class="st-btn st-btn--quiet" type="button" onclick={retry}>{t("Try again")}</button>
    </div>
  {:else if git && git.shown === null && access && access !== "ready"}
    <div class="pr-empty">
      {#if access === "signed_out"}
        <p>{t("Sign in to GitHub in a terminal to work with pull requests here.")}</p>
      {:else if access === "no_gh"}
        <p>{t("Install the GitHub CLI, then sign in to work with pull requests here.")}</p>
      {:else if access === "other_host"}
        <p>{t("Pull requests work with repositories hosted on GitHub.")}</p>
      {:else}
        <p>{t("Add a GitHub remote to this project to work with pull requests.")}</p>
      {/if}
      {#if access === "signed_out" || access === "no_gh"}
        <div class="pr-row">
          <code class="pr-mono">gh auth login</code>
          <CopyButton text="gh auth login" label={t("Copy command")} />
        </div>
      {/if}
    </div>
  {:else if git && git.shown === null && git.status && wanted === undefined}
    <div class="pr-empty">
      <p>{t("This branch has no pull request yet.")}</p>
      {#if canCreate || creating}
        <button class="st-btn st-btn--primary" type="button" aria-busy={creating} disabled={git.running !== null} onclick={() => void git.run({ action: "open_pull" })}>
          {#if creating}<Spinner />{/if}{t("Create pull request")}
        </button>
      {/if}
      {#if git.error}<p class="pr-error" role="alert">{git.error}</p>{/if}
    </div>
  {:else if git}
    <div role="status" aria-label={t("Loading…")}>
      {#each [70, 45, 90, 60, 80] as width (width)}
        <div class="pr-skeleton" style:width={`${width}%`}></div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .description { overflow: hidden; }
  .description.is-clipped { mask-image: linear-gradient(to bottom, #000 70%, transparent); }
  .more { margin-top: 8px; }
</style>
