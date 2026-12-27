<script lang="ts">
  import { type ComponentProps, flushSync, getAllContexts, mount, unmount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { scrollRectIntoThreadView } from "../lib/thread-search-dom";
  import { type CopyPoint, type CopyRows, copyRows, copyTags } from "../lib/thread-copy";
  import { rowEntries } from "../lib/thread-selection";
  import { rowElement, ThreadSelection } from "../lib/thread-selection.svelte";
  import type { ThreadViewport } from "../lib/thread-viewport.svelte";
  import { toast } from "../lib/toast.svelte";
  import type { ThreadItem } from "../lib/types";
  import NewLine from "./NewLine.svelte";
  import ThreadItemView from "./ThreadItemView.svelte";

  interface Props {
    items: ThreadItem[];
    rowIds: readonly string[];
    viewport: ThreadViewport;
    scroller: HTMLElement | undefined;
    content: HTMLElement | undefined;
    /** Item the unread line stands above. */
    newAt: string | undefined;
    activeId: string;
    hitIds: ReadonlySet<string>;
    view: Omit<ComponentProps<typeof ThreadItemView>, "item" | "parentRun" | "startedAt" | "activeId" | "hit" | "onFindRect">;
  }
  /** When the request that a finished answer replies to was sent. */
  function turnStart(index: number): string | undefined {
    const item = items[index];
    if (item?.kind !== "answer" || !item.complete) return undefined;
    const request = items.slice(0, index).findLast((entry) => entry.kind === "message");
    return request?.kind === "message" ? request.at : undefined;
  }

  let { items, rowIds, viewport, scroller, content, newAt, activeId, hitIds, view }: Props = $props();
  const contexts = getAllContexts();
  const onFindRect = ({ top, bottom }: { top: number; bottom: number }) => {
    if (scroller) scrollRectIntoThreadView(scroller, { top, bottom, height: bottom - top });
  };
  const selection = new ThreadSelection();
  const ids = $derived(items.map((item) => item.id));
  // ponytail: a row with a card the person used stays mounted until the thread view goes; save the
  // card's own state instead if long chats ever pile up many of them.
  let touched = $state.raw<readonly string[]>([]);
  const entries = $derived(
    rowEntries(
      ids,
      viewport.range,
      [...selection.pins, ...touched].map((id) => ids.indexOf(id)),
      (index) => viewport.window.offset(index),
    ),
  );

  const fromChat = (item: ThreadItem | undefined) => item?.kind === "message" && item.actor === "agent";
  /** The space above a row: a new turn stands apart, lines from other chats stack like a list. */
  function slotClass(list: readonly ThreadItem[], index: number): string {
    const item = list[index];
    if (index === 0 || item?.kind !== "message" || (fromChat(item) && fromChat(list[index - 1]))) return "thread-slot";
    return fromChat(item) ? "thread-slot is-chat" : "thread-slot is-user";
  }

  function renderer(list: readonly ThreadItem[]): CopyRows["render"] {
    return (index) => {
      const slot = document.createElement("div");
      const item = list[index] as ThreadItem;
      slot.className = slotClass(list, index);
      const row = mount(ThreadItemView, {
        target: slot,
        context: contexts,
        props: { ...view, onFindRect, searchOpen: false, item, parentRun: list[index - 1], activeId: "", hit: false },
      });
      flushSync();
      return { slot, destroy: () => void unmount(row) };
    };
  }

  /** The row and boundary that one end of a range falls on, among the mounted rows. */
  function point(slots: HTMLElement[], node: Node, offset: number, end: boolean): CopyPoint | undefined {
    const probe = document.createRange();
    const side = (slot: HTMLElement) => {
      probe.selectNodeContents(slot);
      return probe.comparePoint(node, offset);
    };
    const slot = end ? slots.findLast((s) => side(s) >= 0) : slots.find((s) => side(s) <= 0);
    if (!slot) return;
    const index = ids.indexOf(slot.dataset.row ?? "");
    if (side(slot) === 0) return { index, node, offset };
    return { index, node: slot, offset: end ? slot.childNodes.length : 0 };
  }

  function copy(event: ClipboardEvent): void {
    const range = document.getSelection()?.rangeCount ? document.getSelection()?.getRangeAt(0) : undefined;
    if (!content || !range || range.collapsed || !scroller?.contains(range.commonAncestorContainer))
      return;
    const slots = [...content.querySelectorAll<HTMLElement>(":scope > [data-row]")];
    const from = point(slots, range.startContainer, range.startOffset, false);
    const to = point(slots, range.endContainer, range.endOffset, true);
    if (!from || !to) return;
    const between = slots.filter((slot) => {
      const index = ids.indexOf(slot.dataset.row ?? "");
      return index >= from.index && index <= to.index;
    });
    // Every row of the selection is on screen: the browser copies it itself, except for tags.
    if (between.length === to.index - from.index + 1) {
      const copied = copyTags(range);
      if (!copied || !event.clipboardData) return;
      event.clipboardData.setData("text/plain", copied.text);
      event.clipboardData.setData("text/html", copied.html);
      event.preventDefault();
      return;
    }
    event.preventDefault();
    const list = [...items];
    const root = content;
    const host = document.createElement("div");
    host.className = "thread-copy";
    host.setAttribute("aria-hidden", "true");
    root.append(host);
    toast.show(t("Copying the selection…"));
    const result = copyRows(
      host,
      { live: (index) => rowElement(root, list[index]?.id ?? ""), render: renderer(list) },
      from,
      to,
    ).finally(() => host.remove());
    const blob = (type: "text/plain" | "text/html") =>
      result.then((copied) => new Blob([type === "text/plain" ? copied.text : copied.html], { type }));
    // One atomic write: the clipboard gets the whole selection or keeps what it had.
    void Promise.resolve()
      .then(() =>
        navigator.clipboard.write([
          new ClipboardItem({ "text/plain": blob("text/plain"), "text/html": blob("text/html") }),
        ]),
      )
      .then(
        () => toast.show(t("Copied")),
        () => toast.error(t("Could not copy. Try again.")),
      );
  }

  $effect(() => {
    if (scroller && content) return selection.attach(scroller, content, () => ids);
  });

  $effect(() => {
    const element = content;
    if (!element) return;
    const keep = (event: Event) => {
      const id = (event.target as Element).closest<HTMLElement>("[data-row]")?.dataset.row;
      if (id && !touched.includes(id)) touched = [...touched, id];
    };
    element.addEventListener("flecten:card-touched", keep);
    return () => element.removeEventListener("flecten:card-touched", keep);
  });
</script>

<svelte:document oncopy={copy} />

{#each entries as entry (entry.key)}
  {#if "height" in entry}
    <div class="thread-spacer" aria-hidden="true" style:height={`${entry.height}px`}></div>
  {:else}
    {@const item = items[entry.index] as ThreadItem}
    <div class={slotClass(items, entry.index)} data-row={item.id} data-thread-key={rowIds[entry.index]} use:viewport.row={rowIds[entry.index] ?? item.id}>
      {#if item.id === newAt}<NewLine />{/if}
      <ThreadItemView {...view} {onFindRect} {item} parentRun={items[entry.index - 1]} startedAt={turnStart(entry.index)} {activeId} hit={hitIds.has(item.id)} />
    </div>
  {/if}
{/each}
