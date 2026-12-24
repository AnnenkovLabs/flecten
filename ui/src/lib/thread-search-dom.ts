import { i18n } from "./i18n.svelte";
import { prefersReducedMotion } from "./motion";
import { normalizeSearchQuery, type ThreadMatch, type ThreadMatchTarget } from "./thread-search";
import type { ThreadViewport } from "./thread-viewport.svelte";
import type { ThreadItem } from "./types";

const HIGHLIGHT_ALL = "flecten-find";
const HIGHLIGHT_ACTIVE = "flecten-find-current";

const SKIP_ANCESTORS =
  "[hidden], script, style, template, .code-copy, .answer-hover-copy, .answer-actions, .message-actions, .action-cancel, .summary-skeleton, [aria-hidden='true']";

const BLOCK_TAGS = new Set([
  "P",
  "DIV",
  "LI",
  "H1",
  "H2",
  "H3",
  "H4",
  "H5",
  "H6",
  "PRE",
  "BLOCKQUOTE",
  "TR",
  "TD",
  "TH",
  "CAPTION",
  "SECTION",
  "ARTICLE",
  "FIGURE",
  "FIGCAPTION",
  "DT",
  "DD",
  "SUMMARY",
]);

interface TextSegmentPart {
  node: Text;
  start: number;
  end: number;
}

function isHiddenOrClosed(node: Text): boolean {
  const parent = node.parentElement;
  if (!parent) return true;
  if (parent.closest(SKIP_ANCESTORS)) return true;
  let details = parent.closest("details");
  while (details) {
    if (!details.open) {
      const summary = details.querySelector(":scope > summary");
      if (!summary || !summary.contains(parent)) return true;
    }
    details = details.parentElement?.closest("details") ?? null;
  }
  return false;
}

function segmentOwner(node: Text, root: Element): Element {
  let cursor = node.parentElement;
  while (cursor && cursor !== root) {
    if (BLOCK_TAGS.has(cursor.tagName)) return cursor;
    cursor = cursor.parentElement;
  }
  return root;
}

function flushSegment(
  parts: TextSegmentPart[],
  rawText: string,
  needle: string,
  matchCase: boolean,
  out: Range[],
): void {
  if (!needle || parts.length === 0 || rawText.length < needle.length) return;
  const haystack = matchCase ? rawText : rawText.toLocaleLowerCase(i18n.locale);
  if (haystack.length !== rawText.length) {
    // Rare locale case-expansion fallback: match per single text node directly.
    for (const part of parts) {
      const local = matchCase ? part.node.data : part.node.data.toLocaleLowerCase(i18n.locale);
      let cursor = 0;
      let hit = local.indexOf(needle, cursor);
      while (hit >= 0) {
        const range = document.createRange();
        range.setStart(part.node, hit);
        range.setEnd(part.node, Math.min(part.node.data.length, hit + needle.length));
        out.push(range);
        cursor = hit + needle.length;
        hit = local.indexOf(needle, cursor);
      }
    }
    return;
  }

  let cursor = 0;
  let hit = haystack.indexOf(needle, cursor);
  while (hit >= 0) {
    const matchEnd = hit + needle.length;
    const startPart = parts.find((part) => hit >= part.start && hit < part.end);
    const endPart = parts.find((part) => matchEnd > part.start && matchEnd <= part.end);
    if (startPart && endPart) {
      const range = document.createRange();
      range.setStart(startPart.node, hit - startPart.start);
      range.setEnd(endPart.node, matchEnd - endPart.start);
      out.push(range);
    }
    cursor = matchEnd;
    hit = haystack.indexOf(needle, cursor);
  }
}

/** Collects DOM Ranges for all visible text matches inside `root`, spanning inline formatting. */
export function collectSearchRanges(root: Element, query: string, matchCase: boolean): Range[] {
  const needle = normalizeSearchQuery(query, matchCase);
  if (!needle) return [];

  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const ranges: Range[] = [];
  let currentOwner: Element | null = null;
  let parts: TextSegmentPart[] = [];
  let buffer = "";

  let current = walker.nextNode();
  while (current) {
    const textNode = current as Text;
    if (textNode.data.length > 0 && !isHiddenOrClosed(textNode)) {
      const owner = segmentOwner(textNode, root);
      if (owner !== currentOwner) {
        flushSegment(parts, buffer, needle, matchCase, ranges);
        currentOwner = owner;
        parts = [];
        buffer = "";
      }
      const start = buffer.length;
      buffer += textNode.data;
      parts.push({ node: textNode, start, end: buffer.length });
    }
    current = walker.nextNode();
  }
  flushSegment(parts, buffer, needle, matchCase, ranges);
  return ranges;
}

function targetContainers(itemEl: HTMLElement, target: ThreadMatchTarget): Element[] {
  switch (target.area) {
    case "item":
      return [itemEl];
    case "answer-markdown": {
      const nodes = Array.from(itemEl.querySelectorAll(".answer > .markdown"));
      return nodes.length > 0 ? nodes : [itemEl];
    }
    case "answer-summary":
      return [];
    case "run-text": {
      const node = itemEl.querySelector(".run-text");
      return node ? [node] : [];
    }
    case "run-reasoning": {
      const node = itemEl.querySelector(`[data-reasoning-index="${target.turnIndex}"] .viewport`);
      return node ? [node] : [];
    }
    case "run-action-head": {
      const node = itemEl.querySelector(
        `[data-action-id="${CSS.escape(target.actionId)}"] > .action-line`,
      );
      return node ? [node] : [];
    }
    case "run-action-detail": {
      const node = itemEl.querySelector(
        `[data-action-id="${CSS.escape(target.actionId)}"] > .action-detail`,
      );
      return node ? [node] : [];
    }
    case "run-action-technical": {
      const node = itemEl.querySelector(
        `[data-action-id="${CSS.escape(target.actionId)}"] details.technical`,
      );
      return node ? [node] : [];
    }
  }
}

/** The thread whose matches are painted: the highlight names are one set for the window. */
let painted: Element | undefined;

export function clearThreadHighlights(owner: Element | undefined): void {
  if (owner !== painted) return;
  painted = undefined;
  if (typeof CSS === "undefined" || !("highlights" in CSS)) return;
  CSS.highlights.delete(HIGHLIGHT_ALL);
  CSS.highlights.delete(HIGHLIGHT_ACTIVE);
}

/** Paints passive and active match highlights via CSS Custom Highlight API and returns active Range. */
export function syncThreadHighlights(
  threadInner: HTMLElement,
  query: string,
  matchCase: boolean,
  activeMatch: ThreadMatch | undefined,
): Range | null {
  // shortcut: two open searches paint only the latest one; keep ranges per thread if that matters.
  painted = threadInner;
  const allRanges = collectSearchRanges(threadInner, query, matchCase);
  let activeRange: Range | null = null;

  if (activeMatch && activeMatch.target.area !== "answer-summary") {
    const itemEl = threadInner.querySelector<HTMLElement>(
      `[data-thread-id="${CSS.escape(activeMatch.itemId)}"]`,
    );
    if (itemEl) {
      const containers = targetContainers(itemEl, activeMatch.target);
      const matching = allRanges.filter((range) =>
        containers.some((container) => container.contains(range.startContainer)),
      );
      if (matching.length > 0) {
        const clamped = Math.min(Math.max(0, activeMatch.occurrence), matching.length - 1);
        activeRange = matching[clamped] ?? null;
      } else {
        const fallback = allRanges.filter((range) => itemEl.contains(range.startContainer));
        activeRange = fallback[0] ?? null;
      }
    }
  }

  if (typeof CSS !== "undefined" && "highlights" in CSS && typeof Highlight !== "undefined") {
    const passive = activeRange ? allRanges.filter((range) => range !== activeRange) : allRanges;
    if (passive.length > 0) CSS.highlights.set(HIGHLIGHT_ALL, new Highlight(...passive));
    else CSS.highlights.delete(HIGHLIGHT_ALL);

    if (activeRange) CSS.highlights.set(HIGHLIGHT_ACTIVE, new Highlight(activeRange));
    else CSS.highlights.delete(HIGHLIGHT_ACTIVE);
  }

  return activeRange;
}

function scrollInnerContainers(scroller: HTMLElement, range: Range): void {
  const startNode = range.startContainer;
  let el = startNode instanceof Element ? startNode : startNode.parentElement;
  while (el && el !== scroller) {
    const style = getComputedStyle(el);
    if (
      el.scrollHeight > el.clientHeight + 2 &&
      (style.overflowY === "auto" || style.overflowY === "scroll")
    ) {
      const rangeRect = range.getBoundingClientRect();
      const boxRect = el.getBoundingClientRect();
      if (rangeRect.top < boxRect.top + 8 || rangeRect.bottom > boxRect.bottom - 8) {
        el.scrollTop += rangeRect.top - boxRect.top - (el.clientHeight - rangeRect.height) / 2;
      }
    }
    if (
      el.scrollWidth > el.clientWidth + 2 &&
      (style.overflowX === "auto" || style.overflowX === "scroll")
    ) {
      const rangeRect = range.getBoundingClientRect();
      const boxRect = el.getBoundingClientRect();
      if (rangeRect.left < boxRect.left + 12 || rangeRect.right > boxRect.right - 12) {
        el.scrollLeft += rangeRect.left - boxRect.left - (el.clientWidth - rangeRect.width) / 2;
      }
    }
    el = el.parentElement;
  }
}

/** Scrolls inner containers and the thread scroller so the exact matched range sits comfortably in view. */
export function scrollRectIntoThreadView(
  scroller: HTMLElement,
  rect: { top: number; bottom: number; height: number },
  forceCenter = false,
): void {
  const view = scroller.getBoundingClientRect();
  const safeTop = view.top + 60;
  const safeBottom = view.bottom - 28;
  if (!forceCenter && rect.top >= safeTop && rect.bottom <= safeBottom) return;

  const targetOffset = Math.max(64, scroller.clientHeight * 0.36);
  const delta = rect.top - view.top - targetOffset;
  const instant = prefersReducedMotion() || Math.abs(delta) > scroller.clientHeight * 3;
  scroller.scrollBy({ top: delta, behavior: instant ? "auto" : "smooth" });
}

export function scrollRangeIntoThreadView(scroller: HTMLElement, range: Range): void {
  scrollInnerContainers(scroller, range);
  const rect = range.getBoundingClientRect();
  if (rect.width === 0 && rect.height === 0) {
    const parent = range.startContainer.parentElement;
    if (!parent) return;
    scrollRectIntoThreadView(scroller, parent.getBoundingClientRect());
    return;
  }
  scrollRectIntoThreadView(scroller, rect);
}

/** Picks the match closest to or below the current viewport top, wrapping to 0 when none below. */
export function pickNearestMatchIndex(
  matches: readonly ThreadMatch[],
  items: readonly ThreadItem[],
  scroller: HTMLElement | undefined,
  threadInner: HTMLElement | undefined,
  viewport: ThreadViewport,
  rowIds: readonly string[],
  query: string,
  matchCase: boolean,
): number {
  if (matches.length === 0 || !scroller || !threadInner) return 0;
  const viewTop = scroller.getBoundingClientRect().top + 56;
  const itemTop = new Map<string, number>();
  for (let i = 0; i < items.length; i += 1) {
    const id = items[i]?.id;
    const key = rowIds[i];
    if (!id || !key) continue;
    const approx = viewport.window.topOf(key);
    if (approx !== undefined) itemTop.set(id, approx);
  }

  const domCache = new Map<string, Range[]>();
  const rangesForItem = (itemId: string): Range[] => {
    const existing = domCache.get(itemId);
    if (existing) return existing;
    const el = threadInner.querySelector<HTMLElement>(`[data-thread-id="${CSS.escape(itemId)}"]`);
    const found = el ? collectSearchRanges(el, query, matchCase) : [];
    domCache.set(itemId, found);
    return found;
  };

  const ordinal = new Map<string, number>();
  for (let i = 0; i < matches.length; i += 1) {
    const match = matches[i];
    if (!match) continue;
    const nthInItem = ordinal.get(match.itemId) ?? 0;
    ordinal.set(match.itemId, nthInItem + 1);
    const el = threadInner.querySelector<HTMLElement>(
      `[data-thread-id="${CSS.escape(match.itemId)}"]`,
    );
    if (el) {
      const rect = el.getBoundingClientRect();
      if (rect.bottom < viewTop) continue;
      if (rect.top >= viewTop) return i;
      const itemRanges = rangesForItem(match.itemId);
      const nth = itemRanges[nthInItem];
      if (!nth || nth.getBoundingClientRect().bottom >= viewTop) return i;
    } else {
      const approx = itemTop.get(match.itemId);
      if (approx !== undefined && approx >= scroller.scrollTop) return i;
    }
  }
  return 0;
}
