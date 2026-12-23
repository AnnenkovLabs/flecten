<script lang="ts">
  import type { PullComment } from "../../../../shared/git";
  import { absoluteTime, relativeTime } from "../../lib/ui-polish";
  import { getContext } from "svelte";
  import { type GitStore, gitKey } from "../../lib/git/store.svelte";
  import Markdown from "../Markdown.svelte";

  let { comment, verdict = "" }: { comment: PullComment; verdict?: string } = $props();
  const git = getContext<GitStore>(gitKey);
</script>

<div class="comment">
  <p class="pr-muted">
    <strong>{comment.author}</strong>
    {#if verdict}<span>{verdict}</span>{/if}
    <span data-tooltip={absoluteTime(comment.createdAt)}>{relativeTime(comment.createdAt)}</span>
  </p>
  <!-- Written by other people: the renderer escapes HTML and sanitizes links. -->
  {#if comment.body.trim()}<Markdown text={comment.body} repository={git.repository} />{/if}
</div>

<style>
  .comment { min-width: 0; padding-block: 6px; }
  p { display: flex; flex-wrap: wrap; gap: 8px; margin: 0; }
  strong { color: var(--text); font-weight: 600; }
</style>
