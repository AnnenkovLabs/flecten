import { isOwnWords } from "./message-types";
import type { ThreadItem } from "./types";

/**
 * The "New" line rule, for project chats and Lines. A read position is a key that survives
 * replay: a tool call id for a Lines message, else the user message it answers plus an ordinal.
 */

/** `news` is something to read; `own` is the person's message; the rest is activity around them. */
export function itemKind(item: ThreadItem): "own" | "news" | "extra" {
  if (item.kind === "message") return isOwnWords(item.actor) ? "own" : "news";
  if (item.kind === "error") return "news";
  if (item.kind !== "answer" || item.lineCard?.kind === "sent") return "extra";
  return item.lineCard || item.text || item.summaryHtml !== undefined ? "news" : "extra";
}

/** Lines messages the server counts as unread. */
function isSay(item: ThreadItem): boolean {
  return item.kind === "answer" && item.lineCard?.kind === "say";
}

/** Undefined while the user message before it has no durable id yet. */
export function itemKey(items: readonly ThreadItem[], index: number): string | undefined {
  const item = items[index];
  if (!item || itemKind(item) !== "news") return;
  if (item.kind === "answer" && item.lineCard) return `card:${item.id}`;
  let ordinal = 0;
  for (let at = index - 1; at >= 0; at -= 1) {
    const before = items[at] as ThreadItem;
    if (itemKind(before) === "own") {
      const message = before.kind === "message" ? before.versions?.variantId : undefined;
      return message && `${message}/${item.kind}:${ordinal}`;
    }
    if (before.kind === item.kind && itemKind(before) === "news") ordinal += 1;
  }
  return `start/${item.kind}:${ordinal}`;
}

export function indexOfKey(items: readonly ThreadItem[], key: string): number {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    if (itemKey(items, index) === key) return index;
  }
  return -1;
}

/**
 * The item the line stands above. `read` is null for a chat never opened on this device and ""
 * when nothing was read in it. `unreadSays` is the server's count for a line: what the person
 * read on another device is not new here.
 */
export function lineStart(
  items: readonly ThreadItem[],
  read: string | null,
  unreadSays?: number,
): number | undefined {
  if (read === null && !unreadSays) return;
  let after = -1;
  if (read) {
    after = indexOfKey(items, read);
    // The position is on another branch of the conversation.
    if (after < 0) return;
  }
  let says = unreadSays ?? 0;
  let oldestSay = items.length;
  for (let index = items.length - 1; index >= 0 && says > 0; index -= 1) {
    if (!isSay(items[index] as ThreadItem)) continue;
    oldestSay = index;
    says -= 1;
  }
  // A reply reads everything before it.
  for (let index = items.length - 1; index > after; index -= 1) {
    if (itemKind(items[index] as ThreadItem) === "own") after = index;
  }
  for (let index = after + 1; index < items.length; index += 1) {
    const item = items[index] as ThreadItem;
    if (itemKind(item) !== "news") continue;
    if (unreadSays !== undefined && isSay(item) && index < oldestSay) continue;
    if (read === null && !isSay(item)) continue;
    let start = index;
    while (start > 0 && itemKind(items[start - 1] as ThreadItem) === "extra") start -= 1;
    return start > 0 ? start : undefined;
  }
  return;
}

/** The last finished item at or before `seen` that can be saved as the read position. */
export function readableAt(
  items: readonly ThreadItem[],
  seen: number,
): { index: number; key: string } | undefined {
  for (let index = Math.min(seen, items.length - 1); index >= 0; index -= 1) {
    const item = items[index] as ThreadItem;
    if (item.kind === "answer" && item.streaming) continue;
    const key = itemKey(items, index);
    if (key) return { index, key };
  }
  return;
}

export function saysAfter(items: readonly ThreadItem[], index: number): number {
  return items.reduce((total, item, at) => total + (at > index && isSay(item) ? 1 : 0), 0);
}

const STORAGE_KEY = "flecten.read-positions";
const MAX_CHATS = 500;

function positions(): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(globalThis.localStorage?.getItem(STORAGE_KEY) ?? "{}");
    return value && typeof value === "object" ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

export function readPosition(chat: string): string | null {
  const value = positions()[chat];
  return typeof value === "string" ? value : null;
}

export function saveReadPosition(chat: string, key: string): void {
  const all = positions();
  if (all[chat] === key) return;
  delete all[chat];
  all[chat] = key;
  const chats = Object.keys(all);
  for (const old of chats.slice(0, Math.max(0, chats.length - MAX_CHATS))) delete all[old];
  try {
    globalThis.localStorage?.setItem(STORAGE_KEY, JSON.stringify(all));
  } catch {
    // A read-only profile keeps no read positions.
  }
}
