<script lang="ts">
  import type { SummaryInteraction } from "../../../shared/summary-interaction";
  import { copyText } from "../lib/clipboard.svelte";
  import type { SummaryDestination } from "../lib/markdown/summary-navigation";
  import type { MessageImage } from "../lib/message-types";
  import { runSearchFocus, type ThreadMatch } from "../lib/thread-search";
  import type { RunAction, ThreadItem } from "../lib/types";
  import Answer from "./Answer.svelte";
  import ApprovalCard from "./ApprovalCard.svelte";
  import CompactionRow from "./CompactionRow.svelte";
  import ErrorCard from "./ErrorCard.svelte";
  import HtmlSummary from "./HtmlSummary.svelte";
  import SentNote from "./lines/SentNote.svelte";
  import NoticeCard from "./NoticeCard.svelte";
  import RunGroup from "./RunGroup.svelte";
  import UserMessage from "./UserMessage.svelte";

  interface Props {
    taskId: string;
    item: ThreadItem;
    parentRun?: ThreadItem | undefined;
    startedAt?: string | undefined;
    toolMirrors: ReadonlyMap<string, RunAction>;
    now: number;
    historyDisabled: boolean;
    searchOpen: boolean;
    query: string;
    matchCase: boolean;
    activeMatch?: ThreadMatch | undefined;
    activeId: string;
    hit: boolean;
    onOpenChanges: (path?: string) => void;
    onRepeat?: ((prompt?: string) => void) | undefined;
    onEditMessage?: ((messageId: string, text: string) => void) | undefined;
    onSelectVersion?: ((messageId: string, variantId: string) => Promise<boolean>) | undefined;
    onOpenImage?: ((images: readonly MessageImage[], index: number) => void) | undefined;
    onNavigateSummary?: ((destination: SummaryDestination) => void) | undefined;
    onSummaryInteraction?:
      | ((taskId: string, summaryId: string, interaction: SummaryInteraction) => void)
      | undefined;
    onFindRect: (rect: { top: number; bottom: number }) => void;
  }

  let {
    taskId,
    item,
    parentRun,
    startedAt,
    toolMirrors,
    now,
    historyDisabled,
    searchOpen,
    query,
    matchCase,
    activeMatch,
    activeId,
    hit,
    onOpenChanges,
    onRepeat,
    onEditMessage,
    onSelectVersion,
    onOpenImage,
    onNavigateSummary,
    onSummaryInteraction,
    onFindRect,
  }: Props = $props();
</script>

<div
  class="thread-item"
  class:is-user={item.kind === "message"}
  class:is-search-hit={hit}
  class:is-search-active={activeId === item.id}
  data-thread-id={item.id}
>
  {#if item.kind === "message"}
    <UserMessage
      text={item.text}
      images={item.images}
      actor={item.actor}
      orchestrator={item.orchestrator}
      reveal={activeId === item.id}
      versions={item.versions}
      at={item.at}
      {now}
      disabled={historyDisabled}
      onEdit={item.versions && onEditMessage ? (text) => { if (item.versions) onEditMessage(item.versions.messageId, text); } : undefined}
      onSelectVersion={item.versions && onSelectVersion ? (variant) => item.versions ? onSelectVersion(item.versions.messageId, variant) : Promise.resolve(false) : undefined}
      {onOpenImage}
    />
  {:else if item.kind === "run"}
    <RunGroup
      id={item.id}
      summary={item.summary}
      sessionId={taskId}
      searchActive={activeId === item.id}
      searchFocus={searchOpen ? runSearchFocus(activeMatch, item.id) : undefined}
      {onOpenChanges}
      {onOpenImage}
    />
  {:else if item.kind === "answer"}
    {#if item.lineCard?.kind === "sent"}
      <SentNote name={item.lineCard.name} sessionId={item.lineCard.sessionId} />
    {:else if item.text || item.summaryHtml !== undefined}
      <Answer
        text={item.text}
        completedSummary={item.complete ? item.summaryHtml : undefined}
        tools={toolMirrors}
        streaming={item.streaming ?? false}
        at={item.at}
        {startedAt}
        {now}
        prompt={parentRun?.kind === "run" ? parentRun.summary.prompt : undefined}
        {onRepeat}
        onNavigate={onNavigateSummary}
      >
        {#snippet children()}
          {#if item.summaryHtml !== undefined}
            <HtmlSummary
              html={item.summaryHtml}
              complete={item.summaryComplete ?? item.complete ?? false}
              variant={item.summaryVariant ?? "summary"}
              hasLead={item.text.trim().length > 0}
              searchQuery={searchOpen ? query : ""}
              searchMatchCase={matchCase}
              searchActiveOccurrence={searchOpen && activeMatch?.itemId === item.id && activeMatch.target.area === "answer-summary" ? activeMatch.occurrence : -1}
              {onFindRect}
              onInteraction={item.summaryVariant !== "status" && onSummaryInteraction ? (interaction) => onSummaryInteraction(taskId, item.id, interaction) : undefined}
              onAction={(action) => {
                if (action.action === "copy") {
                  void copyText(action.payload);
                } else onNavigateSummary?.(action.destination);
              }}
            />
          {/if}
        {/snippet}
      </Answer>
    {/if}
  {:else if item.kind === "approval"}
    <ApprovalCard {item} />
  {:else if item.kind === "compaction"}
    <CompactionRow {item} />
  {:else if item.kind === "notice"}
    <NoticeCard {item} />
  {:else if item.kind === "error"}
    <ErrorCard {item} {onRepeat} />
  {/if}
</div>

<style>
  .thread-item { display: flow-root; border-radius: calc(12px * var(--round)); }
</style>
