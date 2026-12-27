<script lang="ts">
  import { type Snippet, untrack } from "svelte";
  import { showPlaceholders } from "../../../shared/browser-placeholders";
  import { formatDuration } from "../lib/agent";
  import { t } from "../lib/i18n.svelte";
  import type { SummaryDestination } from "../lib/markdown/summary-navigation";
  import { summaryText } from "../lib/markdown/summary-text";
  import { loadOwnData, ownData } from "../lib/private-names.svelte";
  import { themeState } from "../lib/theme.svelte";
  import type { RunAction } from "../lib/types";
  import { relativeTime, timeTitle } from "../lib/ui-polish";
  import SendSelection from "./lines/SendSelection.svelte";
  import CopyButton from "./CopyButton.svelte";
  import Icon from "./Icon.svelte";
  import MirroredMarkdown from "./MirroredMarkdown.svelte";

  interface Props {
    text: string;
    completedSummary?: string | undefined;
    tools?: ReadonlyMap<string, RunAction>;
    streaming?: boolean;
    at?: string | undefined;
    /** When the request was sent. */
    startedAt?: string | undefined;
    now?: number;
    prompt?: string | undefined;
    onRepeat?: ((prompt?: string) => void) | undefined;
    onNavigate?: ((destination: SummaryDestination) => void) | undefined;
    children?: Snippet;
  }

  let {
    text,
    completedSummary,
    tools = new Map(),
    streaming = false,
    at,
    startedAt,
    now = Date.now(),
    prompt,
    onRepeat,
    onNavigate,
    children,
  }: Props = $props();

  // The person reads their own values where the model wrote a placeholder. Never passwords.
  const shown = $derived(showPlaceholders(text, ownData.entries));
  $effect(() => {
    if (text.includes("[[")) untrack(loadOwnData);
  });

  const relative = $derived(at ? relativeTime(at, new Date(now)) : "");
  /** Flexure names the time of the whole work once, at its end. */
  const took = $derived(
    themeState.current === "flexure" && at && startedAt
      ? formatDuration(Date.parse(at) - Date.parse(startedAt))
      : "",
  );
  const title = $derived(at ? timeTitle(at, new Date(now)) : "");
</script>

<div class="answer" class:is-streaming={streaming}>
  <MirroredMarkdown text={shown} {tools} {streaming} {onNavigate} />
  {@render children?.()}
  {#if completedSummary !== undefined}
    <div class="answer-foot is-pinned">
      <div class="answer-actions">
        <SendSelection/><CopyButton text={() => [shown, summaryText(completedSummary)].filter(Boolean).join("\n\n")} label={t("Copy response")} />
        {#if onRepeat}
          <button
            class="st-icon-btn"
            type="button"
            aria-label={t("Retry")}
            data-tooltip={t("Retry")}
            onclick={() => onRepeat(prompt)}
          >
            <Icon name="refresh" size={14} />
          </button>
        {/if}
      </div>
      {#if at && relative}
        <time class="answer-time" datetime={at} data-tooltip={title}>{[took, relative].filter(Boolean).join(" · ")}</time>
      {/if}
    </div>
  {:else if !streaming && text.trim().length > 0}
    <div class="answer-hover-copy">
      <SendSelection/><CopyButton text={shown} label={t("Copy response")} />
    </div>
  {/if}
</div>

<style>
  .answer {
    position: relative;
    max-width: none;
    margin-top: 12px;
    color: var(--text-body);
    font-size: calc(var(--prose-size) * var(--text-scale, 1));
    line-height: 1.62;
    text-wrap: pretty;
    transition: opacity 180ms var(--ease);
  }

  .answer.is-streaming {
    opacity: 0.96;
  }

  .answer-hover-copy {
    position: absolute;
    top: -2px;
    right: 0;
    opacity: 0;
    transition: opacity 140ms var(--ease);
  }

  .answer:hover .answer-hover-copy,
  .answer:focus-within .answer-hover-copy {
    opacity: 1;
  }

  .answer-foot {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 26px;
    margin-top: 4px;
    opacity: 0.78;
    transition: opacity 150ms var(--ease);
  }

  .answer:hover .answer-foot,
  .answer:focus-within .answer-foot {
    opacity: 1;
  }

  @media (pointer: coarse) {
    .answer-foot {
      opacity: 1;
    }
  }

  .answer-time {
    color: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
  }

  .answer-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
</style>
