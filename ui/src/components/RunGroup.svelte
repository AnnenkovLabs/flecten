<script lang="ts">
  import { untrack } from "svelte";
  import { formatLiveDuration } from "../lib/agent";
  import { actionCard } from "../lib/agent-cards/state";
  import { countLabel } from "../lib/format";
  import { i18n, t } from "../lib/i18n.svelte";
  import type { MessageImage } from "../lib/message-types";
  import { expandable } from "../lib/motion";
  import { buildRunEntries, ledgerEntries } from "../lib/run/action-groups";
  import { reasoningPreviewLine } from "../lib/run/worker-mirrors";
  import { widgetUri } from "../lib/mcp/app-names";
  import { themeState } from "../lib/theme.svelte";
  import type { RunSearchFocus } from "../lib/thread-search";
  import type { RunSummary } from "../lib/types";
  import AgentCards from "./agent-cards/AgentCards.svelte";
  import BrowserRequest from "./agent-cards/BrowserRequest.svelte";
  import FileChangeChip from "./FileChangeChip.svelte";
  import GeneratedImages from "./GeneratedImages.svelte";
  import Icon from "./Icon.svelte";
  import McpWidget from "./mcp/McpWidget.svelte";
  import PlanCard from "./PlanCard.svelte";
  import ReasoningBlock from "./ReasoningBlock.svelte";
  import RunActionGroup from "./RunActionGroup.svelte";
  import RunActionRow from "./RunActionRow.svelte";

  interface Props {
    id: string;
    summary: RunSummary;
    /** Chat that holds the durable copies of the pictures. */
    sessionId?: string;
    searchActive?: boolean;
    searchFocus?: RunSearchFocus | undefined;
    onOpenChanges?: (path?: string) => void;
    onOpenImage?: ((images: readonly MessageImage[], index: number) => void) | undefined;
  }

  let { id, summary, sessionId, searchActive = false, searchFocus, onOpenChanges, onOpenImage }: Props = $props();
  /** Flexure lists every call in the open; only a very long finished run starts folded. */
  const ledger = $derived(themeState.current === "flexure");
  let expanded = $state(untrack(() => ledger && (summary.live === true || summary.actions <= 60)));
  let detailsMounted = $state(false);
  $effect(() => {
    if (expanded) detailsMounted = true;
  });
  let wasFailed = false;
  let wasSearchActive = false;
  let now = $state(Date.now());
  const timeFormat = $derived(new Intl.DateTimeFormat(i18n.locale, { timeStyle: "medium" }));
  const timeRange = $derived.by(() => {
    if (summary.startedAt === undefined || !Number.isFinite(summary.startedAt)) return "";
    const start = timeFormat.format(new Date(summary.startedAt));
    if (summary.finishedAt !== undefined && Number.isFinite(summary.finishedAt)) {
      return `${start} - ${timeFormat.format(new Date(summary.finishedAt))}`;
    }
    return start;
  });
  const summaryTooltip = $derived(
    `${expanded ? t("Hide actions") : t("Show actions")}${timeRange ? ` · ${timeRange}` : ""}`,
  );
  const liveStart = $derived(summary.live ? summary.startedAt : undefined);
  const duration = $derived(
    liveStart === undefined ? summary.duration : formatLiveDuration(now - liveStart),
  );
  $effect(() => {
    if (liveStart === undefined) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 1_000);
    return () => clearInterval(timer);
  });
  const latest = $derived(summary.list.at(-1));
  const liveReasoning = $derived(
    summary.live
      ? summary.turns.findLast((turn) => turn.reasoningStreaming === true && turn.reasoning.length > 0)
      : undefined,
  );
  const liveReasoningLine = $derived(
    liveReasoning ? reasoningPreviewLine(liveReasoning.reasoning) : "",
  );
  // Pictures have their own card below, so they are not repeated as a preview row.
  const pictures = $derived(summary.list.filter((action) => action.tool === "generate_image"));
  const plans = $derived(summary.list.filter((action) => action.tool === "plan_submit"));
  const widgets = $derived(sessionId ? summary.list.filter((action) => widgetUri(action)) : []);
  const preview = $derived(
    summary.list.filter(
      (action) =>
        action.tool !== "generate_image" &&
        !actionCard(action) &&
        ((action.tool === "task" && action.running) || action.id === latest?.id),
    ),
  );
  const thinkingPreview = $derived(Boolean(liveReasoningLine) && !latest?.running);
  let cachedTimeline: ReturnType<typeof buildRunEntries> = [];
  const timeline = $derived.by(() => {
    if (!detailsMounted) return [];
    if (!expanded) return cachedTimeline;
    const entries = buildRunEntries(summary.turns, summary.list);
    cachedTimeline = ledger ? ledgerEntries(entries) : entries;
    return cachedTimeline;
  });
  const additions = $derived(summary.files.reduce((sum, file) => sum + file.add, 0));
  const deletions = $derived(summary.files.reduce((sum, file) => sum + (file.del ?? 0), 0));

  const detailsId = $derived(`run-details-${id}`);
  const actionLabel = $derived(
    summary.actions > 0
      ? `${countLabel(summary.actions, "action")}`
      : summary.live
        ? t("thinking")
        : t("thought"),
  );
  $effect(() => {
    if (summary.failed && !wasFailed) expanded = true;
    wasFailed = summary.failed === true;
  });
  $effect(() => {
    if ((searchActive && !wasSearchActive) || searchFocus) expanded = true;
    wasSearchActive = searchActive;
  });
</script>

<div class="run" class:is-live={summary.live} class:is-expanded={expanded}>
  <div class="run-head">
    <button
      class="run-summary"
      type="button"
      aria-expanded={expanded}
      aria-controls={detailsId}
      data-tooltip={summaryTooltip}
      onclick={() => (expanded = !expanded)}
    >
      <span class="run-status" aria-hidden="true">
        {#if summary.live}
          <span class="run-live-dot"></span>
        {:else}
          <span class="run-check" class:is-failed={summary.failed} class:is-stopped={summary.stopped}>
            <Icon
              name={summary.failed ? "x" : summary.stopped ? "stop" : "check"}
              size={14}
              stroke={2}
            />
          </span>
        {/if}
      </span>
      <span class="run-title">
        {summary.live
          ? t("Working")
          : summary.failed
            ? t("Error")
            : summary.stopped
              ? t("Stopped")
              : t("Worked")} {duration}
      </span>
      <span class="sep" aria-hidden="true">·</span>
      <span class="run-count">{actionLabel}</span>
      <span class="chevron" class:is-open={expanded}>
        <Icon name="chevron-right" size={12} />
      </span>
    </button>
  </div>

  {#if summary.live && !expanded && (thinkingPreview || preview.length > 0)}
    <div class="run-preview">
      {#if thinkingPreview}
        <div class="run-thinking-preview">
          <span class="run-thinking-icon" aria-hidden="true"><Icon name="brain" size={14} /></span>
          <span class="run-thinking-label">{t("Thinking")}</span>
          <span class="run-thinking-text">{liveReasoningLine}</span>
        </div>
      {:else}
        {#each preview as action (action.id)}<RunActionRow {action} />{/each}
      {/if}
    </div>
  {/if}

  <div class="run-details" id={detailsId} use:expandable={expanded}>
    {#if detailsMounted}
      {#each timeline as entry (entry.kind === "action" ? entry.action.id : entry.id)}
        {#if entry.kind === "reasoning"}
          <ReasoningBlock
            text={entry.turn.reasoning}
            streaming={entry.turn.reasoningStreaming ?? false}
            startedAt={entry.turn.reasoningStartedAt}
            reasoningMs={entry.turn.reasoningMs}
            turnIndex={entry.turn.index}
            searchOpen={searchFocus?.turnIndex === entry.turn.index}
          />
        {:else if entry.kind === "group"}
          <RunActionGroup
            group={entry}
            searchFocus={searchFocus?.groupId === entry.id ? searchFocus : undefined}
          />
        {:else}
          <RunActionRow
            action={entry.action}
            repeat={ledger && entry.repeat === true}
            searchFocus={searchFocus?.actionId === entry.action.id ? searchFocus : undefined}
          />
        {/if}
      {/each}
      {#if summary.files.length > 0}
        <div class="file-changes">
          {#each summary.files as file (file.path)}
            <FileChangeChip {file} onOpen={onOpenChanges ? () => onOpenChanges?.(file.path) : undefined} />
          {/each}
        </div>
      {/if}
    {/if}
  </div>

  {#each pictures as action (action.id)}<GeneratedImages {action} {sessionId} {onOpenImage} />{/each}
  {#if sessionId}{#each widgets as action (action.id)}<McpWidget {action} {sessionId} />{/each}{/if}
  {#each plans as action (action.id)}<PlanCard {action} />{/each}
  {#if sessionId}
    {#each summary.list.filter((action) => action.tool === "browser_act") as action (action.id)}
      <BrowserRequest {action} {sessionId} />
    {/each}
  {/if}

  {#if summary.text}
    <p class="run-text">{summary.text}</p>
  {/if}

  <AgentCards actions={summary.list} {sessionId} {onOpenImage} />

  {#if summary.files.length > 0 && !expanded}
    <div class="run-files-row">
      {#snippet filesSummary()}
        <Icon name="file" size={13} />
        <span>{countLabel(summary.files.length, "file")}</span>
        <span class="add">+{additions}</span>
        {#if deletions}<span class="del">−{deletions}</span>{/if}
      {/snippet}
      {#if onOpenChanges}
        <button class="run-files" type="button" onclick={() => onOpenChanges?.(summary.files[0]?.path)}>
          {@render filesSummary()}<Icon name="chevron-right" size={12} />
        </button>
      {:else}
        <span class="run-files">{@render filesSummary()}</span>
      {/if}
    </div>
  {/if}
</div>

<style>
  .run {
    margin-top: 10px;
  }

  .run-head {
    display: flex;
    align-items: center;
    min-width: 0;
  }

  .run-summary {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    min-height: 28px;
    margin-left: -6px;
    padding: 2px 8px 2px 6px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    line-height: 1.4;
    text-align: left;
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .run-summary:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
    color: var(--text-2);
  }

  .run-summary:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .run-status {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
  }

  .run-title {
    white-space: nowrap;
  }

  .run-count {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .run-live-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--primary);
    animation:
      run-pulse 3.2s ease-in-out infinite,
      run-morph 4.2s var(--ease-jelly) infinite;
  }

  @keyframes run-pulse {
    0%,
    100% {
      opacity: 0.4;
    }
    50% {
      opacity: 1;
    }
  }

  @keyframes run-morph {
    0%,
    100% {
      border-radius: 50%;
      transform: scale(1);
    }
    36% {
      border-radius: 64% 36% 52% 48%;
      transform: scale(1.22);
    }
    68% {
      border-radius: 42% 58% 38% 62%;
      transform: scale(0.9);
    }
  }

  .run-check {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    color: var(--success);
  }

  .run-check.is-failed {
    color: var(--warning);
  }

  .run-check.is-stopped {
    color: var(--muted);
  }

  .chevron {
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    flex: none;
    opacity: 0.7;
    transition:
      transform 180ms var(--ease),
      opacity 150ms var(--ease);
  }

  .run-summary:hover .chevron {
    opacity: 1;
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  .sep {
    color: color-mix(in srgb, var(--text) 24%, transparent);
  }

  .run-details,
  .run-preview {
    display: grid;
    gap: 1px;
    margin: 2px 0 0 7px;
    padding: 2px 0 2px 10px;
    border-left: 1px solid var(--line);
  }

  .run-thinking-preview {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 28px;
    padding: 2px 6px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.4;
  }

  .run-thinking-icon {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--muted);
  }

  .run-thinking-label {
    flex: none;
    color: var(--text-2);
    font-weight: 450;
  }

  .run-thinking-text {
    min-width: 0;
    overflow: hidden;
    font-size: 12.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .run-files-row {
    margin: 4px 0 0 24px;
  }

  .run-files {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
    padding: 0 9px;
    border-radius: calc(7px * var(--round));
    background: color-mix(in srgb, var(--text) 2%, transparent);
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.07),
      inset 0 1px 0 rgba(255, 255, 255, 0.055);
    color: var(--text-2);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    transition:
      background var(--t-touch) var(--ease),
      box-shadow var(--t-touch) var(--ease);
  }

  button.run-files:hover {
    background: color-mix(in srgb, var(--text) 4.5%, transparent);
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.12),
      inset 0 1px 0 rgba(255, 255, 255, 0.07);
  }

  .run-files:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .run-text {
    max-width: none;
    margin-top: 12px;
    color: var(--text-body);
    font-size: calc(var(--prose-size) * var(--text-scale, 1));
    line-height: 1.62;
    text-wrap: pretty;
  }

  .file-changes {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 6px 0 2px 6px;
  }
</style>
