<script lang="ts">
  import type { PullDetail } from "../../../../shared/git";
  import { t } from "../../lib/i18n.svelte";
  import { attempt } from "../../lib/git/attempt";
  import type { GitStore } from "../../lib/git/store.svelte";
  import PullComment from "./PullComment.svelte";
  import PullReply from "./PullReply.svelte";

  let { git, detail }: { git: GitStore; detail: PullDetail } = $props();

  const verdicts = $derived({
    approved: t("approved"),
    changes_requested: t("requested changes"),
    commented: t("reviewed"),
    dismissed: t("review dismissed"),
  });
  const reviews = $derived(
    detail.reviews.filter((review) => review.verdict !== "commented" || review.body.trim()),
  );
  const send = (body: string) =>
    attempt(() => git.act({ number: detail.pull.number, operation: "comment", body }));
</script>

{#if reviews.length || detail.reviewers.length}
  <section class="pr-section">
    <h3>{t("Reviewers")}</h3>
    {#if detail.reviewers.length}
      <p class="pr-muted">{t("Waiting for: {0}", [detail.reviewers.join(", ")])}</p>
    {/if}
    <ul class="pr-list">
      {#each reviews as review (review.id)}
        <li><PullComment comment={review} verdict={verdicts[review.verdict]} /></li>
      {/each}
    </ul>
  </section>
{/if}

<section class="pr-section">
  <h3>{t("Conversation")}</h3>
  <ul class="pr-list">
    {#each detail.comments as comment (comment.id)}
      <li><PullComment {comment} /></li>
    {/each}
  </ul>
  <PullReply label={t("Write a comment")} button={t("Comment")} disabled={git.acting !== null} onSend={send} />
</section>
