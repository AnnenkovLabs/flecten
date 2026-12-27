<script lang="ts">
  import { planReview } from "../lib/plan-review.svelte";
  import { browserRequests, requestOpen } from "../lib/browser/requests";
  import type { SummaryInteraction } from "../../../shared/summary-interaction";
  import { t } from "../lib/i18n.svelte";
  import { type Snippet, onDestroy, onMount, tick, untrack } from "svelte";
  import { isInnerScrollable, restoredThreadTop, saveThreadPosition, threadPosition } from "../lib/thread-position";
  import { listenThreadSearch, selectedThreadText } from "../lib/thread-shortcuts";
  import { EndGlide } from "../lib/thread-glide";
  import { ThreadViewport } from "../lib/thread-viewport.svelte";
  import { threadMinimapTurns, threadRevision, threadRowKeys } from "../lib/thread-window";
  import { NewLine, openAtLine, watchReading } from "../lib/new-line.svelte";
  import { rowElement } from "../lib/thread-selection.svelte";
  import type { PendingToolCall, ThreadItem } from "../lib/types";
  import { buildThreadMatches, type ThreadMatch } from "../lib/thread-search";
  import { clearThreadHighlights, pickNearestMatchIndex, scrollRangeIntoThreadView, scrollRectIntoThreadView, syncThreadHighlights } from "../lib/thread-search-dom";
  import { focusComposer } from "../lib/ui-polish";
  import { useChat } from "../lib/run/chat-scope";
  import { conversationItems, workerMirrors } from "../lib/run/worker-mirrors";
  import type { SummaryDestination } from "../lib/markdown/summary-navigation";
  import type { MessageImage } from "../lib/message-types";
  import ImageLightboxModal from "./image-viewer/ImageLightboxModal.svelte";
  import JumpToLatest from "./JumpToLatest.svelte";
  import LiveRun from "./LiveRun.svelte";
  import ThreadRows from "./ThreadRows.svelte";
  import ThreadSearch from "./ThreadSearch.svelte";
  import TimelineMinimap from "./TimelineMinimap.svelte";
  import ToolCallProgress from "./ToolCallProgress.svelte";
  import "./thread.css";
  interface Props {
    taskId: string;
    items: ThreadItem[];
    live: boolean;
    busy: boolean;
    historyDisabled?: boolean | undefined;
    liveLabel: string;
    pendingCalls: PendingToolCall[];
    onOpenChanges: (path?: string) => void;
    onRepeat?: (prompt?: string) => void;
    header?: Snippet;
    retryUntil?: number | undefined;
    onEditMessage?: ((messageId: string, text: string) => void) | undefined;
    onSelectVersion?: ((messageId: string, variantId: string) => Promise<boolean>) | undefined;
    onNavigateSummary?: (destination: SummaryDestination) => void;
    onSummaryInteraction?: ((taskId: string, summaryId: string, interaction: SummaryInteraction) => void) | undefined;
  }
  let {
    taskId,
    items: entries,
    live,
    busy,
    historyDisabled = busy,
    liveLabel,
    pendingCalls,
    onOpenChanges,
    onRepeat,
    header,
    retryUntil,
    onEditMessage, onSelectVersion, onNavigateSummary, onSummaryInteraction,
  }: Props = $props();
  const requests = browserRequests();
  const NEAR_BOTTOM = 72;
  const side = useChat();
  let scroller = $state() as HTMLDivElement;
  let threadInner = $state() as HTMLDivElement;
  let threadHeader: HTMLDivElement;
  let focusToken = $state(0);
  const toolMirrors = $derived(workerMirrors(entries));
  const items = $derived(
    conversationItems(entries).filter(
      (item) => item.kind !== "approval" || item.state !== "pending",
    ),
  );
  let now = $state(Date.now());
  let following = $state(true);
  let unread = $state(0);
  let seenMessages = 0;
  let currentTask = "";
  let restoring = false;
  let lastTop = 0;
  let anchorTimer: ReturnType<typeof setTimeout> | undefined;
  let searchOpen = $state(false);
  let query = $state("");
  let lastQuery = "";
  let matchCase = $state(false);
  let searchIndex = $state(0);
  let shouldScrollMatch = false;
  let lightbox = $state<{ images: readonly MessageImage[]; index: number } | null>(null);
  const viewport = $derived(new ThreadViewport());
  const rowIds = $derived(threadRowKeys(items));
  const window = $derived(viewport.range);
  const newLine = new NewLine();
  let reading: ReturnType<typeof watchReading> | undefined;
  let placing = false;
  const revision = $derived(threadRevision(items));
  const messageCount = $derived(
    items.reduce((total, item) => total + (item.kind === "message" || item.kind === "answer" ? 1 : 0), 0),
  );
  const matches = $derived(
    searchOpen ? buildThreadMatches(items, query, { matchCase, tools: toolMirrors }) : [],
  );
  const activeMatch = $derived(matches[searchIndex] as ThreadMatch | undefined);
  const hitIds = $derived(new Set(matches.map((match) => match.itemId)));
  const activeId = $derived(activeMatch?.itemId ?? "");
  const minimapTurns = $derived(threadMinimapTurns(items));
  export function jumpToMessage(id: string): void {
    const key = rowIds[items.findIndex((item) => item.id === id)];
    if (!key || !viewport.navigation.scrollable) return;
    releaseFollow();
    const selector = `[data-thread-id="${CSS.escape(id)}"]`;
    const index = rowIds.indexOf(key);
    if (index < window.start || index >= window.end) viewport.reveal(key);
    void tick().then(() => {
      const target = threadInner?.querySelector<HTMLElement>(selector);
      if (!target || !scroller) return;
      const delta = target.getBoundingClientRect().top - scroller.getBoundingClientRect().top - 20;
      const remaining = distanceToEnd() - delta;
      if (remaining <= 1) return jumpToBottom();
      // Virtual row compensation and the near-end follow zone can interrupt a smooth jump.
      const instant = window.before > 0 || window.after > 0 || remaining <= NEAR_BOTTOM ||
        globalThis.matchMedia("(prefers-reduced-motion: reduce)").matches;
      scroller.scrollBy({ top: delta, behavior: instant ? "auto" : "smooth" });
      if (instant) lastTop = scroller.scrollTop;
      viewport.scroll();
    });
  }
  async function placeLine(chat: string): Promise<void> {
    placing = true;
    await openAtLine({
      scroller,
      row: () => rowElement(threadInner, newLine.at ?? ""),
      stale: () => chat !== taskId || !newLine.at,
      toEnd: () => {
        following = true;
        followEnd();
      },
      reveal: () => {
        const index = items.findIndex((item) => item.id === newLine.at);
        following = false;
        unread = items.slice(index).filter((item) => item.kind === "message" || item.kind === "answer").length;
        seenMessages = messageCount - unread;
        viewport.reveal(rowIds[index] ?? "");
      },
      moved: () => {
        viewport.scroll();
        lastTop = scroller.scrollTop;
      },
    });
    placing = false;
    reading?.check();
  }
  function distanceToEnd(): number {
    if (!scroller) return 0;
    return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight;
  }
  function releaseFollow(): void {
    if (!following) return;
    following = false;
    seenMessages = messageCount;
  }
  const glide = new EndGlide(() => ({ scroller, content: threadInner }), () => following, (top) => { lastTop = top; viewport.scroll(); });
  function followEnd(): void {
    if (!scroller || scroller.clientHeight === 0) return;
    // A resize or render can run before the browser delivers the user's queued scroll event.
    if (releaseFollowOnScrollUp()) {
      onScroll();
      return;
    }
    glide.follow(lastTop);
  }
  function releaseFollowOnScrollUp(): boolean {
    if (scroller.scrollTop >= lastTop - 1 || distanceToEnd() <= 1) return false;
    releaseFollow();
    return true;
  }
  function onScroll(): void {
    viewport.scroll();
    if (restoring || taskId !== currentTask || scroller.clientHeight === 0) return;
    const movedDown = scroller.scrollTop > lastTop + 1;
    const movedUp = releaseFollowOnScrollUp();
    lastTop = scroller.scrollTop;
    const distance = distanceToEnd();
    if (!movedUp && (distance <= 1 || (movedDown && distance <= NEAR_BOTTOM))) {
      following = true;
      unread = 0;
      seenMessages = messageCount;
    }
    rememberPosition(false);
    clearTimeout(anchorTimer);
    if (!following) anchorTimer = setTimeout(() => rememberPosition(true), 150);
  }
  function rememberPosition(withAnchor = true): void {
    if (!currentTask) return;
    if (withAnchor && scroller?.isConnected) {
      viewport.scroll();
      lastTop = scroller.scrollTop;
    }
    const anchor = withAnchor && !following ? viewport.anchor() : undefined;
    saveThreadPosition(currentTask, {
      top: lastTop,
      atEnd: following,
      seenMessages,
      ...(anchor ? { anchor } : {}),
    });
  }
  function jumpToBottom(): void {
    following = true;
    unread = 0;
    seenMessages = messageCount;
    rememberPosition(false);
    if (!scroller) return;
    const reduce = globalThis.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const instant = reduce || distanceToEnd() > scroller.clientHeight * 4;
    scroller.scrollTo({ top: scroller.scrollHeight, behavior: instant ? "auto" : "smooth" });
  }
  function syncNearestMatch(): void {
    const nextMatches = buildThreadMatches(items, query, { matchCase, tools: toolMirrors });
    searchIndex = pickNearestMatchIndex(
      nextMatches,
      items,
      scroller,
      threadInner,
      viewport,
      rowIds,
      query,
      matchCase,
    );
    shouldScrollMatch = true;
  }
  function openSearch(initialQuery?: string): void {
    const wasOpen = searchOpen;
    if (initialQuery !== undefined) {
      query = initialQuery;
      lastQuery = initialQuery;
    } else if (!wasOpen) {
      const selected = scroller ? selectedThreadText(scroller) : "";
      if (selected) {
        query = selected;
        lastQuery = selected;
      } else if (!query && lastQuery) {
        query = lastQuery;
      }
    }
    if (wasOpen) focusToken += 1;
    else searchOpen = true;
    if (query.trim().length > 0 && (!wasOpen || initialQuery !== undefined)) {
      syncNearestMatch();
    }
  }
  function onQueryChange(next: string): void {
    query = next;
    lastQuery = next;
    syncNearestMatch();
  }
  function onToggleMatchCase(): void {
    matchCase = !matchCase;
    syncNearestMatch();
  }
  function stepSearch(delta: number): void {
    if (matches.length === 0) return;
    searchIndex = (searchIndex + delta + matches.length) % matches.length;
    shouldScrollMatch = true;
  }
  function closeSearch(): void {
    if (!searchOpen) return;
    lastQuery = query;
    searchOpen = false;
    if (distanceToEnd() <= 1) following = true;
    searchIndex = 0;
    shouldScrollMatch = false;
    clearThreadHighlights(threadInner);
    if (scroller.closest('[role="tabpanel"]')?.querySelector(".prompt-editor")) focusComposer(side?.id);
    else scroller.focus({ preventScroll: true });
  }
  $effect.pre(() => {
    const nextTask = taskId;
    const ids = rowIds;
    if (nextTask === currentTask) {
      untrack(() => viewport.setRows(nextTask, ids));
      return;
    }
    untrack(() => {
      rememberPosition();
      viewport.setRows(nextTask, ids);
      clearThreadHighlights(threadInner);
    });
    currentTask = nextTask;
    const saved = threadPosition(nextTask);
    following = saved?.atEnd ?? true;
    seenMessages = saved?.seenMessages ?? messageCount;
    unread = Math.max(0, messageCount - seenMessages);
    searchOpen = false;
    query = "";
    lastQuery = "";
    searchIndex = 0;
    shouldScrollMatch = false;
    restoring = true;
    void tick().then(() => {
      if (currentTask !== nextTask || !scroller) return;
      viewport.refreshInset();
      const anchored = saved?.anchor && !saved.atEnd ? viewport.restore(saved.anchor) : undefined;
      glide.jump(anchored ?? restoredThreadTop(saved, scroller.scrollHeight, scroller.clientHeight));
      restoring = false;
    });
  });
  $effect.pre(() => {
    revision;
    live;
    if (scroller && !restoring) untrack(() => releaseFollowOnScrollUp());
  });
  $effect(() => {
    revision;
    live;
    if (restoring) return;
    if (searchOpen) {
      seenMessages = messageCount;
      return;
    }
    if (following) {
      seenMessages = messageCount;
      unread = 0;
      untrack(() => followEnd());
      return;
    }
    unread = Math.max(0, messageCount - seenMessages);
  });
  $effect(() => {
    void [revision, live, items];
    const chat = taskId;
    untrack(() => {
      const watching = following && document.hasFocus() && (scroller?.clientHeight ?? 0) > 0;
      if (newLine.update(chat, items, watching)) void placeLine(chat);
      reading?.check();
    });
  });
  $effect(() => {
    const { start, end } = window;
    void [start, end];
    untrack(() => viewport.syncAfterRender());
  });

  $effect(() => {
    const element = scroller;
    if (!element || !threadInner) return;
    const onWheel = (event: WheelEvent): void => {
      if (event.deltaY < 0 && element.scrollHeight > element.clientHeight + 1 && !isInnerScrollable(element, event.target, event.deltaY)) {
        releaseFollow();
      }
    };
    element.addEventListener("wheel", onWheel, { passive: true });
    const detach = viewport.attach(
      element,
      threadInner,
      () => following && !searchOpen,
      () => {
        if (restoring || searchOpen) return;
        if (following) followEnd();
        else if (!viewport.navigation.below) onScroll();
      },
      (top) => { lastTop = top; },
      threadHeader,
    );
    return () => {
      element.removeEventListener("wheel", onWheel);
      glide.stop();
      detach();
    };
  });

  $effect(() => {
    if (!searchOpen) return;
    if (matches.length === 0) {
      searchIndex = 0;
    } else if (searchIndex >= matches.length) {
      searchIndex = matches.length - 1;
    }
  });

  $effect(() => {
    if (!searchOpen) {
      untrack(() => clearThreadHighlights(threadInner));
      return;
    }
    const currentQuery = query;
    const currentCase = matchCase;
    const currentMatch = activeMatch;
    const needsScroll = shouldScrollMatch;
    void [matches.length, window.start, window.end];

    if (currentMatch) {
      following = false;
      const key = rowIds[items.findIndex((item) => item.id === currentMatch.itemId)];
      if (key) untrack(() => viewport.reveal(key));
    }

    void tick()
      .then(() => tick())
      .then(() => {
        if (!searchOpen || !threadInner) return;
        if (currentQuery !== query || currentCase !== matchCase) return;
        const activeRange = syncThreadHighlights(threadInner, currentQuery, currentCase, currentMatch);
        if (!needsScroll || !currentMatch || !scroller) return;
        shouldScrollMatch = false;
        if (activeRange) {
          scrollRangeIntoThreadView(scroller, activeRange);
        } else if (currentMatch.target.area !== "answer-summary") {
          const target = threadInner.querySelector<HTMLElement>(
            `[data-thread-id="${CSS.escape(currentMatch.itemId)}"]`,
          );
          if (target) scrollRectIntoThreadView(scroller, target.getBoundingClientRect());
        }
      });
  });
  onDestroy(() => {
    clearTimeout(anchorTimer);
    clearThreadHighlights(threadInner);
    rememberPosition(true);
  });

  onMount(() => {
    reading = watchReading(scroller, ".thread-inner > [data-row]", () => newLine.refocus(items), (row) => {
      if (!placing) newLine.read(items, items.findIndex((item) => item.id === row.dataset.row));
    });
    const timer = setInterval(() => (now = Date.now()), 30_000);
    const unlisten = listenThreadSearch(scroller, {
      searchOpen: () => searchOpen,
      open: openSearch,
      step: stepSearch,
      close: closeSearch,
    });
    return () => {
      reading?.destroy();
      clearInterval(timer);
      unlisten();
    };
  });
</script>
<div class="thread-stage">
  <div class="sr-only" role="status">{newLine.at ? t("New messages") : ""}</div>
  {#if searchOpen}
    <ThreadSearch
      bind:query
      bind:matchCase
      index={searchIndex}
      count={matches.length}
      {focusToken}
      onQueryChange={onQueryChange}
      onToggleMatchCase={onToggleMatchCase}
      onStep={stepSearch}
      onClose={closeSearch}
    />
  {/if}
<div
  class="thread"
  tabindex="-1"
  bind:this={scroller}
  role="log"
  aria-label={t("Task progress")}
  aria-busy={busy ? "true" : undefined}
  onscroll={onScroll}
>
  <div class="thread-inner" bind:this={threadInner}>
    <div class="thread-header" bind:this={threadHeader}>{@render header?.()}</div>
    <ThreadRows
      {items}
      {rowIds}
      {viewport}
      {scroller}
      content={threadInner}
      newAt={newLine.at}
      {activeId}
      {hitIds}
      view={{
        taskId, toolMirrors, now, historyDisabled, searchOpen, query, matchCase, activeMatch,
        onOpenChanges, onRepeat, onEditMessage, onSelectVersion, onNavigateSummary, onSummaryInteraction,
        onOpenImage: (images, index) => (lightbox = { images, index }),
      }}
    />

    <!-- A compaction row says what is happening; a second "working" line would contradict it. -->
    {#if live && !requestOpen(requests, side?.id) && !planReview.waitingIn(taskId) && !items.some(item => item.kind === "compaction" && item.state === "running")}
      <LiveRun label={liveLabel} {retryUntil} />
      {#if pendingCalls.length > 0}
        <ToolCallProgress calls={pendingCalls} />
      {/if}
    {/if}
  </div>
</div>

  {#if !following && viewport.navigation.below}
    <JumpToLatest {unread} reviewing={items.some(item => item.kind === "approval" && item.state === "pending")} onJump={jumpToBottom} />
  {/if}
  {#if viewport.navigation.scrollable}
    <TimelineMinimap turns={minimapTurns} row={viewport.navigation.row} atEnd={!viewport.navigation.below} onSelect={jumpToMessage} />
  {/if}
  {#if lightbox}
    <ImageLightboxModal images={lightbox.images} initialIndex={lightbox.index} sessionId={taskId} onClose={() => (lightbox = null)} />
  {/if}
</div>
