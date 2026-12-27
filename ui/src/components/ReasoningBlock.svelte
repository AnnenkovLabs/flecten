<script lang="ts">
  import { tick } from "svelte";
  import { formatDuration, formatLiveDuration } from "../lib/agent";
  import { t } from "../lib/i18n.svelte";
  import { expandable } from "../lib/motion";
  import { reasoningPreviewLine } from "../lib/run/worker-mirrors";
  import Icon from "./Icon.svelte";
  import Markdown from "./Markdown.svelte";

  interface Props {
    text: string;
    streaming: boolean;
    startedAt?: number | undefined;
    reasoningMs?: number | undefined;
    livePreview?: boolean | undefined;
    turnIndex?: number | undefined;
    searchOpen?: boolean | undefined;
  }

  let { text, streaming, startedAt, reasoningMs, livePreview = false, turnIndex, searchOpen = false }: Props = $props();
  const uid = $props.id();
  const bodyId = `reasoning-body-${uid}`;

  let open = $state(false);
  let userToggled = $state(false);
  let viewport = $state<HTMLDivElement | null>(null);
  let now = $state(Date.now());

  const expanded = $derived(userToggled ? open : (livePreview && streaming) || open);
  const liveDuration = $derived(
    streaming && startedAt !== undefined ? formatLiveDuration(now - startedAt) : "",
  );
  const duration = $derived(
    reasoningMs === undefined ? "" : formatDuration(reasoningMs),
  );
  const previewLine = $derived(streaming && !expanded ? reasoningPreviewLine(text) : "");

  $effect(() => {
    if (!streaming || startedAt === undefined) return;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });

  $effect(() => {
    if (!expanded || !streaming || !viewport) return;
    text;
    viewport.scrollTop = viewport.scrollHeight;
  });

  $effect(() => {
    if (searchOpen) {
      userToggled = true;
      open = true;
    }
  });
  function toggle(): void {
    userToggled = true;
    open = !expanded;
    if (!open) return;
    void tick().then(() => viewport?.scrollTo({ top: 0 }));
  }
</script>

<div class="reasoning" data-reasoning-index={turnIndex}>
  <button
    class="reasoning-head"
    type="button"
    aria-expanded={expanded}
    aria-controls={bodyId}
    data-tooltip={expanded ? t("Hide reasoning") : t("Show reasoning")}
    onclick={toggle}
  >
    <span class="reasoning-icon" aria-hidden="true">
      <Icon name="brain" size={14} />
    </span>
    <span class="reasoning-label">
      {streaming ? t("Thinking") : duration ? t("Thought for {0}", [duration]) : t("Reasoning")}
    </span>
    {#if previewLine}
      <span class="reasoning-inline-preview">{previewLine}</span>
    {/if}
    <span class="reasoning-trail">
      {#if liveDuration}
        <span class="reasoning-time">{liveDuration}</span>
      {/if}
      <span class="chevron" class:is-open={expanded}><Icon name="chevron-right" size={12} /></span>
    </span>
  </button>

  <div class="reasoning-body" id={bodyId} use:expandable={expanded}>
    <div class="viewport" class:is-streaming={streaming} bind:this={viewport}>
      {#if expanded}
        <Markdown {text} {streaming} />
      {/if}
    </div>
  </div>
</div>

<style>
  .reasoning {
    position: relative;
    isolation: isolate;
    min-width: 0;
  }

  .reasoning-head {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 2px 6px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    font-size: 13px;
    line-height: 1.4;
    text-align: left;
    transition:
      background 160ms var(--ease),
      color 160ms var(--ease);
  }

  button.reasoning-head:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
    color: var(--text-2);
  }

  button.reasoning-head:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .reasoning-icon {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--muted);
  }

  .reasoning-label {
    flex: none;
    white-space: nowrap;
  }

  .reasoning-inline-preview {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 12.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
    opacity: 0.78;
  }

  .reasoning-trail {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex: none;
    margin-left: auto;
  }

  .reasoning-time {
    min-width: 36px;
    color: var(--muted);
    font-size: 12px;
    text-align: right;
    font-variant-numeric: tabular-nums;
    opacity: 0.85;
  }

  .chevron {
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    flex: none;
    opacity: 0.6;
    transition:
      transform 180ms var(--ease),
      opacity 150ms var(--ease);
  }

  button.reasoning-head:hover .chevron {
    opacity: 1;
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  .reasoning-body {
    min-width: 0;
  }

  .viewport {
    max-height: 160px;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 6px 6px 8px 30px;
    color: var(--muted);
    font-size: calc(13px * var(--text-scale, 1));
    line-height: 1.6;
    mask-image: linear-gradient(
      to bottom,
      transparent,
      black 8px,
      black calc(100% - 8px),
      transparent
    );
    -webkit-mask-image: linear-gradient(
      to bottom,
      transparent,
      black 8px,
      black calc(100% - 8px),
      transparent
    );
  }

  .viewport.is-streaming {
    overflow-y: hidden;
    mask-image: linear-gradient(to bottom, transparent, black 8px);
    -webkit-mask-image: linear-gradient(to bottom, transparent, black 8px);
  }

  .viewport :global(.markdown) {
    max-width: none;
    background: transparent;
    color: var(--muted);
    font-size: calc(13px * var(--text-scale, 1));
    line-height: 1.6;
  }

  .viewport :global(.markdown > :last-child) {
    margin-bottom: 0;
  }

  .viewport :global(.markdown h1),
  .viewport :global(.markdown h2),
  .viewport :global(.markdown h3),
  .viewport :global(.markdown h4),
  .viewport :global(.markdown h5),
  .viewport :global(.markdown h6) {
    margin: 10px 0 4px;
    color: var(--text-2);
    font-size: calc(13.5px * var(--text-scale, 1));
    line-height: 1.35;
  }

  .viewport :global(.markdown strong) {
    color: var(--text-2);
  }

  .viewport :global(.markdown code) {
    padding: 1px 4px;
    background: color-mix(in srgb, var(--text) 6%, transparent);
    color: var(--text-2);
    font-size: 0.92em;
  }

  .viewport :global(.markdown pre) {
    padding: 8px 10px;
    background: var(--surface);
  }

  .viewport :global(.markdown pre code) {
    font-size: calc(var(--code-font-size, 13px) - 1px);
  }

  .viewport :global(.markdown .code-block) {
    margin-bottom: 8px;
    background: var(--surface);
  }

  .viewport :global(.markdown .code-head) {
    min-height: 28px;
    padding: 2px 6px 2px 8px;
  }

  .viewport :global(.markdown .code-lang) {
    font-size: 12px;
  }

  .viewport :global(.markdown .code-block pre) {
    padding: 6px 8px;
  }

  .viewport :global(.markdown table) {
    margin: 8px 0;
  }

  .viewport :global(.markdown th),
  .viewport :global(.markdown td) {
    padding: 4px 8px;
  }

  .viewport :global(.markdown a) {
    color: var(--text-2);
  }
</style>
