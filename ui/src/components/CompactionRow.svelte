<script module lang="ts">
  import { SvelteSet } from "svelte/reactivity";

  /** Rows the reader opened. Kept outside the component: virtualized rows are remounted. */
  const openRows = new SvelteSet<string>();
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { formatLiveDuration } from "../lib/agent";
  import { shortTokens } from "../lib/context-meter.svelte";
  import { t } from "../lib/i18n.svelte";
  import type { MessageKey } from "../lib/i18n/catalogs";
  import { useChat } from "../lib/run/chat-scope";
  import { compactContext, controlCompaction } from "../lib/run/intents";
  import type { CompactionItem } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Markdown from "./Markdown.svelte";

  let { item }: { item: CompactionItem } = $props();
  const side = useChat();

  const REASONS: Record<NonNullable<CompactionItem["reason"]>, MessageKey | ""> = {
    nothing_to_compact: "The chat is still short",
    no_reduction: "The summary would not have been shorter",
    summarize_failed: "The model could not write the summary",
    circuit_open: "Summaries failed several times in a row",
    invalid_budget: "The model's context window is too small",
    hook_denied: "A hook blocked it",
    trimmed: "Older tool output was cut instead of summarized",
    aborted: "",
    interrupted: "",
    error: "",
  };
  const TITLES: Record<CompactionItem["state"], MessageKey> = {
    scheduled: "Will compact before the next step",
    running: "Compacting the chat",
    done: "Chat compacted",
    failed: "Could not compact the chat",
    cancelled: "Compaction stopped. The history is unchanged",
    interrupted: "Compaction was interrupted. The history is unchanged",
  };

  // Only a change seen on screen animates, not a row scrolled back into view.
  const mountedState = untrack(() => item.state);
  const open = $derived(openRows.has(item.id));
  let now = $state(Date.now());
  $effect(() => {
    if (item.state !== "running") return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  const elapsed = $derived(
    item.state === "running" && item.startedAt
      ? formatLiveDuration(now - item.startedAt)
      : "",
  );
  const sizes = $derived(
    item.state === "done" && item.before !== undefined && item.after !== undefined
      ? `${shortTokens(item.before)} → ${shortTokens(item.after)}`
      : "",
  );
  const notes = $derived.by(() => {
    const list: string[] = [];
    if (item.state === "failed") {
      const reason = item.reason ? REASONS[item.reason] : "";
      if (reason) list.push(t(reason));
      else if (item.detail) list.push(item.detail);
    }
    if (item.trigger === "automatic") list.push(t("The chat got too long for the model"));
    else if (item.trigger === "agent") list.push(t("The agent asked for it"));
    if (item.focus) list.push(t("Focus: {0}", [item.focus]));
    if (item.fallback) list.push(t("The summary model failed, so a simpler summary was made."));
    return list;
  });

  function toggle(): void {
    if (!openRows.delete(item.id)) openRows.add(item.id);
  }
</script>

{#snippet title()}
  <span class="title">
    {t(TITLES[item.state])}{#if sizes}<span class="figures">, {sizes}</span>{/if}
  </span>
  {#if item.owner === "worker"}<span class="owner">{t("Worker")}</span>{/if}
{/snippet}

<div class="compaction" data-state={item.state} class:is-changed={item.state !== mountedState}>
  <div class="line">
    <div class="body">
      {#key item.state}
        <div class="status">
          <Icon name="layers" size={14} />
          {#if item.summary}
            <button class="disclosure" type="button" aria-expanded={open} onclick={toggle}>
              {@render title()}
              <Icon name="chevron-down" size={12} />
            </button>
          {:else}
            <span role="status">{@render title()}</span>
          {/if}
          {#if elapsed}<span class="figures elapsed" aria-hidden="true">{elapsed}</span>{/if}
          {#if item.state === "scheduled"}
            <button class="action" type="button" onclick={() => controlCompaction(side?.id, "cancel")}>{t("Cancel")}</button>
          {:else if item.state === "running"}
            <button class="action" type="button" onclick={() => controlCompaction(side?.id, "stop")}>{t("Stop")}</button>
          {:else if item.state === "failed"}
            <button class="action" type="button" onclick={() => compactContext(side?.id, item.focus)}>{t("Try again")}</button>
          {/if}
        </div>
      {/key}
      {#if notes.length > 0}<p class="notes">{notes.join(" · ")}</p>{/if}
    </div>
  </div>
  {#if open && item.summary}
    <div class="summary">
      <p class="only">{t("You can still read the messages above. The agent now works from this summary and the latest messages.")}</p>
      <Markdown text={item.summary} />
    </div>
  {/if}
</div>

<style>
  .compaction { margin-top: 16px; color: var(--muted); font-size: 12.5px; line-height: 1.45; }

  .line { display: flex; align-items: flex-start; gap: 12px; }
  /* The rules run through the title, not through the middle of the notes under it. */
  .line::before,
  .line::after { content: ""; flex: 1 1 0; min-width: 12px; height: 1px; margin-top: 14px; background: var(--line-strong); }

  .body { min-width: 0; max-width: min(100%, 560px); text-align: center; }
  .status { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 4px 8px; min-height: 28px; }
  .status > :global(.icon) { flex: none; }
  .title { color: var(--text-2); }
  .figures { font-variant-numeric: tabular-nums; }
  .owner { color: var(--muted); }
  .owner::before { content: "· "; }
  .notes { margin: 0; overflow-wrap: anywhere; text-wrap: pretty; }
  [data-state="failed"] .status > :global(.icon) { color: var(--error); }

  .disclosure,
  .action {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 0 8px;
    border-radius: calc(7px * var(--round));
    font-size: 12.5px;
    transition: background-color 150ms var(--ease), color 150ms var(--ease), scale var(--t-release) var(--ease);
  }
  .disclosure { color: var(--text-2); }
  .action { background: var(--raised); color: var(--text); }
  .disclosure:hover { background: var(--raised); }
  .action:hover { background: var(--raised-hover); }
  .disclosure:active,
  .action:active { scale: 0.96; }
  .disclosure :global(.icon) { transition: rotate 150ms var(--ease); }
  .disclosure[aria-expanded="true"] :global(.icon) { rotate: 180deg; }

  .summary { margin-top: 8px; padding: 12px 0 4px; border-bottom: 1px solid var(--line-strong); color: var(--text-body); font-size: 13.5px; text-align: start; }
  .only { margin: 0 0 10px; color: var(--muted); font-size: 12.5px; text-wrap: pretty; }

  .is-changed .status { animation: settle 200ms var(--ease); }
  [data-state="running"] .status > :global(.icon) { animation: breathe 1.6s ease-in-out infinite; }
  @keyframes settle { from { opacity: 0; } }
  @keyframes breathe { 50% { opacity: 0.35; } }

  @media (pointer: coarse) {
    .status { min-height: 44px; }
    .line::before,
    .line::after { margin-top: 22px; }
    .disclosure,
    .action { min-height: 44px; }
  }
  @media (prefers-reduced-motion: reduce) {
    .status,
    .status > :global(.icon) { animation: none !important; }
    .disclosure :global(.icon) { transition: none; }
  }
</style>
