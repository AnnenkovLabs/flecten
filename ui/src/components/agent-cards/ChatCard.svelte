<script lang="ts">
  import { onMount } from "svelte";
  import type { AgentCard } from "../../../../shared/agent-cards";
  import { suggestedChats } from "../../lib/agent-cards/chats.svelte";
  import { chatState } from "../../lib/agent-cards/state";
  import { chatLinks } from "../../lib/chats";
  import { t } from "../../lib/i18n.svelte";
  import Spinner from "../git/Spinner.svelte";
  import Icon from "../Icon.svelte";
  import "./cards.css";

  let { card }: { card: Extract<AgentCard, { kind: "chat_card" }> } = $props();
  const chats = chatLinks();
  let expanded = $state(false);
  const listed = $derived(chats?.title(card.chatId) !== undefined);
  const error = $derived(suggestedChats.errors[card.chatId]);
  const phase = $derived(
    chatState({
      exists: listed || suggestedChats.exists[card.chatId],
      starting: suggestedChats.starting[card.chatId] === true,
      error,
    }),
  );

  onMount(() => {
    if (!listed && !suggestedChats.exists[card.chatId]) void suggestedChats.check(card.chatId);
  });

  const start = () => suggestedChats.start(card.chatId, card.title, card.brief);
</script>

<section class="agent-card feedback-surface" data-feedback="neutral" aria-label={card.title}>
  <div class="agent-row">
    <span class="agent-icon" aria-hidden="true"><Icon name="chat" size={18} /></span>
    <div class="agent-text">
      <p class="agent-title">{card.title}</p>
      {#if phase === "failed"}
        <p class="agent-meta is-error is-clamped" role="alert" data-tooltip={error}>{error}</p>
      {:else}
        <!-- The brief is what Start sends, so it can be read before pressing it. -->
        <button class="agent-brief" type="button" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
          <span class="agent-meta" class:is-clamped={!expanded}>{expanded ? card.brief : (card.reason ?? card.brief)}</span>
        </button>
      {/if}
    </div>
    <div class="agent-actions">
      {#if phase === "open"}
        <button class="st-btn" type="button" onclick={() => chats?.open(card.chatId)}>{t("Open chat")}</button>
      {:else if phase === "starting"}
        <button class="st-btn" type="button" disabled aria-busy="true"><Spinner />{t("Starting…")}</button>
      {:else if phase === "failed"}
        <button class="st-btn" type="button" onclick={start}>{t("Retry")}</button>
      {:else}
        <button class="st-btn st-btn--primary" type="button" disabled={phase === "checking"} onclick={start}>{t("Start")}</button>
      {/if}
    </div>
  </div>
</section>

<style>
  .agent-brief {
    display: block;
    width: 100%;
    padding: 0;
    border-radius: calc(4px * var(--round));
    text-align: start;
  }

  .agent-brief:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .agent-brief .agent-meta {
    white-space: pre-wrap;
  }

  .agent-brief .agent-meta:not(.is-clamped) {
    display: block;
  }
</style>
