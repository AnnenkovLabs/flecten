<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { useChat } from "../lib/run/chat-scope";
  import { continueTask } from "../lib/run/intents";
  import type { NoticeItem } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { item }: { item: NoticeItem } = $props();
  const side = useChat();
</script>

<div class="notice feedback-surface" data-feedback={item.tone === "warn" ? "warn" : "neutral"}>
  <Icon name={item.icon} size={14} />
  <div class="notice-body" role="status">
    <p class="notice-text">{item.text}</p>
    {#if item.meta}
      <p class="notice-meta">{item.meta}</p>
    {/if}
  </div>
  {#if item.action === "continue"}
    <button class="notice-btn" type="button" onclick={() => continueTask(side?.id)}>
      <Icon name="chevron-right" size={13} /> {t("Continue")} </button>
  {/if}
</div>

<style>
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: start;
    gap: 6px 10px;
    margin-top: 12px;
    padding: 8px 10px 8px 12px;
    color: var(--text-2);
  }

  .notice > :global(.icon) {
    flex: none;
    color: var(--feedback-tint);
    margin-top: 2px;
  }

  .notice-body {
    flex: 1 1 150px;
    min-width: 0;
  }

  .notice-text {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  .notice-meta {
    margin: 2px 0 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  .notice-btn {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 5px;
    min-height: 30px;
    max-inline-size: 100%;
    margin-inline-start: auto;
    text-align: start;
    padding: 0 10px;
    border-radius: calc(7px * var(--round));
    background: var(--raised);
    color: var(--text);
    font-size: 12.5px;
    transition: background 150ms var(--ease);
  }

  .notice-btn:hover {
    background: var(--raised-hover);
  }
</style>
