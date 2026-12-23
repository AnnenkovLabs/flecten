<script lang="ts">
  import type { PullDetail, PullThread } from "../../../../shared/git";
  import { t } from "../../lib/i18n.svelte";
  import { attempt } from "../../lib/git/attempt";
  import { reviewPrompt } from "../../lib/git/fix-prompts";
  import type { GitStore } from "../../lib/git/store.svelte";
  import PullComment from "./PullComment.svelte";
  import PullReply from "./PullReply.svelte";
  import Spinner from "./Spinner.svelte";

  let { git, detail, thread, onOpenFile }: {
    git: GitStore;
    detail: PullDetail;
    thread: PullThread;
    onOpenFile?: ((path: string, line?: number) => void) | undefined;
  } = $props();

  const HUNK_LINES = 6;
  const where = $derived(thread.line === null ? thread.path : `${thread.path}:${thread.line}`);
  const hunk = $derived(thread.hunk ? thread.hunk.trimEnd().split("\n").slice(-HUNK_LINES) : []);
  let replying = $state(false);
  let resolving = $state(false);

  const reply = (body: string) =>
    attempt(() => git.act({ number: detail.pull.number, operation: "reply", threadId: thread.id, body }));

  async function resolve(): Promise<void> {
    resolving = true;
    await attempt(() =>
      git.act({ number: detail.pull.number, operation: "resolve", threadId: thread.id, resolved: !thread.resolved }),
    );
    resolving = false;
  }
</script>

<article class="thread">
  <div class="pr-row">
    <button class="place pr-mono" type="button" data-tooltip={t("Open file")} onclick={() => onOpenFile?.(thread.path, thread.line ?? undefined)}>{where}</button>
    {#if thread.outdated}<span class="pr-muted">{t("outdated")}</span>{/if}
  </div>
  {#if hunk.length}
    <pre class="hunk">{#each hunk as line, index (index)}<span class:add={line.startsWith("+")} class:del={line.startsWith("-")}>{line || " "}</span>{/each}</pre>
  {/if}
  {#each thread.comments as comment (comment.id)}
    <PullComment {comment} />
  {/each}
  {#if replying}
    <PullReply label={t("Reply to this thread")} button={t("Send")} disabled={git.acting !== null} onSend={reply} onCancel={() => (replying = false)} />
  {:else}
    <div class="pr-row">
      <button class="st-btn st-btn--sm st-btn--quiet" type="button" onclick={() => (replying = true)}>{t("Reply")}</button>
      {#if detail.canWrite}
        <button class="st-btn st-btn--sm st-btn--quiet" type="button" aria-busy={resolving} disabled={git.acting !== null} onclick={resolve}>
          {#if resolving}<Spinner />{/if}{thread.resolved ? t("Unresolve") : t("Resolve")}
        </button>
      {/if}
      {#if !thread.resolved && detail.pull.state === "open"}
        <button class="st-btn st-btn--sm st-btn--quiet" type="button" onclick={() => git.draft(reviewPrompt(detail.pull, [thread]))}>{t("Fix")}</button>
      {/if}
    </div>
  {/if}
</article>

<style>
  .thread { min-width: 0; padding-block: 6px; }
  .place { min-height: var(--control-sm-h); color: var(--text); text-align: start; }
  .place:hover { text-decoration: underline; }
  .hunk {
    margin: 4px 0;
    overflow-x: auto;
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.7;
    tab-size: 2;
    white-space: pre;
  }
  .hunk span { display: block; width: max-content; min-width: 100%; padding-inline: 8px; }
  .hunk .add { background: rgba(88, 140, 92, 0.1); color: var(--text); }
  .hunk .del { background: rgba(160, 80, 80, 0.1); color: var(--text); }
</style>
