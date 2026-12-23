<script lang="ts">
  import { chatLinks } from "../lib/chats";
  import { t } from "../lib/i18n.svelte";
  import { expandable } from "../lib/motion";
  import { relativeTime, timeTitle } from "../lib/ui-polish";
  import Icon from "./Icon.svelte";
  import Markdown from "./Markdown.svelte";

  /** What the agent of another chat wrote here: one line that unfolds the text. */
  let { text, from, at, now, reveal = false }: {
    text: string;
    from?: string | undefined;
    at?: string | undefined;
    now: number;
    /** Search landed in the text. */
    reveal?: boolean;
  } = $props();

  const chats = chatLinks();
  const title = $derived(from ? chats?.title(from) : undefined);
  /** The words around the title, which stands out from them. */
  const around = $derived(t("Message from {0}", ["\u0000"]).split("\u0000"));
  const uid = $props.id();
  const bodyId = `chat-message-${uid}`;
  let open = $state(false);

  $effect(() => { if (reveal) open = true; });
</script>

<div class="chat-message" data-actor="agent">
  <div class="line">
    <button class="toggle" type="button" aria-expanded={open} aria-controls={bodyId} onclick={() => (open = !open)}>
      <span class="icon" aria-hidden="true"><Icon name="chat" size={14} /></span>
      <span class="label">{#if title}{around[0]}<b>{title}</b>{around[1]}{:else}{t("Message from another chat")}{/if}</span>
      <span class="chevron" class:is-open={open} aria-hidden="true"><Icon name="chevron-right" size={12} /></span>
      {#if at}<time datetime={at} data-tooltip={timeTitle(at, new Date(now))}>{relativeTime(at, new Date(now))}</time>{/if}
    </button>
    {#if from && title}
      <button class="go" type="button" onclick={() => chats?.open(from)}>{t("Open chat")}</button>
    {/if}
  </div>
  <div id={bodyId} use:expandable={open}><div class="body"><Markdown {text} /></div></div>
</div>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .toggle {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 28px;
    padding: 2px 6px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.4;
    text-align: left;
  }

  .toggle,
  .go {
    border-radius: calc(6px * var(--round));
    transition: background 150ms var(--ease), color 150ms var(--ease);
  }

  .toggle:hover,
  .go:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
  }

  .toggle:focus-visible,
  .go:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .icon,
  .chevron {
    display: grid;
    flex: none;
    place-items: center;
    width: 16px;
    height: 16px;
  }

  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .label b {
    color: var(--text-2);
    font-weight: 500;
  }

  .chevron {
    margin-left: -4px;
    transition: transform 180ms var(--ease);
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  time {
    flex: none;
    margin-left: auto;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .go {
    flex: none;
    height: 28px;
    padding: 0 8px;
    color: var(--text-2);
    font-size: 12px;
  }

  .go:hover {
    color: var(--text);
  }

  .body {
    padding: 4px 6px 8px 30px;
    color: var(--text-2);
    font-size: calc(14px * var(--text-scale, 1));
    overflow-wrap: anywhere;
  }

  @media (prefers-reduced-motion: reduce) {
    .chevron { transition: none; }
  }

  @media (max-width: 480px) {
    time { display: none; }
  }

  @media (pointer: coarse) {
    .toggle,
    .go { min-height: 44px; }
  }
</style>
