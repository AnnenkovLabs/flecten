<script lang="ts">
  import { tick } from "svelte";
  import type { BrowserLogEntry } from "../../../../shared/browser";
  import type { BrowserStore } from "../../lib/browser/store.svelte";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    store: BrowserStore;
    sessionId: string;
    source: "console" | "network";
    /** Every page has its own log, so switching pages starts the list over. */
    pageId: number;
  }

  let { store, sessionId, source, pageId }: Props = $props();

  let list: HTMLDivElement;
  let entries = $state.raw<BrowserLogEntry[]>([]);

  const bad = (entry: BrowserLogEntry) =>
    entry.failed || entry.kind === "error" || (entry.status ?? 0) >= 400;
  /** A request is listed when it starts; its time and size arrive later, under the same id. */
  const pending = (entry: BrowserLogEntry) =>
    entry.kind !== "navigation" &&
    (entry.ms === undefined ? !entry.failed : entry.bytes === undefined && !entry.failed);
  const size = (bytes: number) =>
    bytes < 1000 ? `${bytes} B` : `${formatNumber(Math.round(bytes / 1000))} kB`;

  $effect(() => {
    const command = { action: "logs", sessionId, source } as const;
    void pageId;
    let after = 0;
    let busy = false;
    let stopped = false;
    entries = [];
    async function poll(): Promise<void> {
      if (busy || document.hidden || !list.checkVisibility()) return;
      busy = true;
      try {
        const fresh = (await store.command({ ...command, after })).logs ?? [];
        if (fresh.length && !stopped) {
          const follow = list.scrollHeight - list.scrollTop - list.clientHeight < 8;
          entries = [...entries.filter((entry) => entry.id <= after), ...fresh].slice(-500);
          const waiting = source === "network" ? entries.slice(-100).find(pending) : undefined;
          after = waiting ? waiting.id - 1 : (entries.at(-1)?.id ?? 0);
          if (follow) {
            await tick();
            list.scrollTop = list.scrollHeight;
          }
        }
      } catch {
        // The browser is closing or restarting; the next poll answers.
      } finally {
        busy = false;
      }
    }
    void poll();
    const timer = setInterval(() => void poll(), 1000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  });
</script>

<div class="logs" bind:this={list} id="browser-logs" role="region" aria-label={source === "console" ? t("Console") : t("Network")}>
  {#each entries as entry (entry.id)}
    {#if entry.kind === "navigation"}
      <div class="mark" title={entry.text}><span>{entry.text}</span></div>
    {:else}
      <div class="entry" class:is-bad={bad(entry)} class:is-warning={entry.kind === "warning"}>
        {#if source === "network"}
          <span class="method">{entry.method ?? ""}</span>
          <span class="status">{entry.failed && !entry.status ? t("Failed") : (entry.status ?? "")}</span>
        {:else}
          <span class="level">{entry.kind}</span>
        {/if}
        <span class="text" title={entry.text}>{entry.text}</span>
        {#if source === "network"}
          <span class="kind">{entry.kind}</span>
          <span class="number">{entry.bytes === undefined ? "" : size(entry.bytes)}</span>
          <span class="number">{entry.ms === undefined ? "" : t("{0} ms", [formatNumber(Math.round(entry.ms))])}</span>
        {/if}
      </div>
    {/if}
  {:else}
    <p>{source === "console" ? t("No messages yet") : t("No requests yet")}</p>
  {/each}
</div>

<style>
  .logs {
    height: 152px;
    flex: none;
    overflow-y: auto;
    overscroll-behavior: contain;
    border-top: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 11.5px;
    line-height: 1.5;
    font-variant-numeric: tabular-nums;
    user-select: text;
  }

  .entry {
    display: flex;
    gap: 8px;
    align-items: baseline;
    padding: 2px 12px;
    border-bottom: 1px solid var(--line);
    color: var(--text-2);
  }

  .mark {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 4px 12px;
    color: var(--muted);
  }

  .mark::before,
  .mark::after {
    content: "";
    flex: 0 0 12px;
    height: 1px;
    background: var(--line);
  }

  .mark::after {
    flex: 1 0 12px;
  }

  .mark span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .entry.is-warning {
    color: var(--warning);
  }

  .entry.is-bad {
    color: var(--error);
  }

  .method,
  .status,
  .level,
  .kind,
  .number {
    flex: none;
  }

  .method {
    width: 6ch;
    overflow: hidden;
  }

  .status {
    min-width: 3ch;
  }

  .level {
    width: 7ch;
    overflow: hidden;
    color: var(--muted);
  }

  .is-bad .level,
  .is-warning .level {
    color: inherit;
  }

  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind {
    color: var(--muted);
  }

  .number {
    min-width: 7ch;
    color: var(--muted);
    text-align: end;
  }

  p {
    padding: 12px;
    color: var(--muted);
    font-family: var(--font);
    font-size: 12px;
  }
</style>
