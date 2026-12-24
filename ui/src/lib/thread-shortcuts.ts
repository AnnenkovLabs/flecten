import { THREAD_SEARCH_EVENT, type ThreadSearchDetail } from "./ui-polish";

/** Focused controls own search; workspace tabs supply the owner when focus is in chrome. */
export function ownsThreadShortcut(scroller: HTMLElement): boolean {
  if (!scroller.checkVisibility()) return false;
  const focused = document.activeElement;
  if (focused?.closest(".monaco-editor, .xterm")) return false;
  // A side chat takes a shortcut only with the focus inside it; anywhere else it is the main one's.
  const side = scroller.closest("[data-side-chat]");
  if ((focused?.closest("[data-side-chat]") ?? null) !== side) return false;
  if (side) return true;
  const pane = focused?.closest('[role="tabpanel"]');
  if (pane) return pane.contains(scroller);
  const tab =
    focused?.closest('[role="tab"]') ??
    scroller.closest(".task-workspace")?.querySelector('[role="tab"][aria-selected="true"]');
  const paneId = tab?.getAttribute("aria-controls");
  return !paneId || scroller.closest('[role="tabpanel"]')?.id === paneId;
}

function isAsciiLetter(char: string): boolean {
  return char.length === 1 && ((char >= "a" && char <= "z") || (char >= "A" && char <= "Z"));
}

/** Matches by key on Latin layouts and falls back to physical code on non-Latin layouts (e.g. Cyrillic). */
export function matchesShortcutKey(event: KeyboardEvent, letter: string, code: string): boolean {
  if (isAsciiLetter(event.key)) return event.key.toLowerCase() === letter;
  return event.code === code;
}

/** Returns selected single-line text inside the thread to pre-fill Ctrl+F like Chrome. */
export function selectedThreadText(scroller: HTMLElement): string {
  const selection = globalThis.getSelection?.();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return "";
  const anchor = selection.anchorNode;
  if (!anchor || !scroller.contains(anchor)) return "";
  const element = anchor instanceof Element ? anchor : anchor.parentElement;
  if (element?.closest("input, textarea, [contenteditable='true']")) return "";
  const raw = selection.toString().trim();
  if (!raw || raw.length > 200 || raw.includes("\n") || raw.includes("\r")) return "";
  return raw;
}

/** Handles Ctrl/Cmd+F, F3, Ctrl/Cmd+G, and Escape for thread search. */
export function handleThreadSearchKeydown(
  event: KeyboardEvent,
  scroller: HTMLElement | undefined,
  handlers: {
    searchOpen: () => boolean;
    open: () => void;
    step: (delta: number) => void;
    close: () => void;
  },
): void {
  if (!scroller || !ownsThreadShortcut(scroller) || event.defaultPrevented) return;
  const modifier = event.metaKey || event.ctrlKey;
  if (
    modifier &&
    !event.altKey &&
    matchesShortcutKey(event, "f", "KeyF") &&
    !document.querySelector("dialog[open]")
  ) {
    event.preventDefault();
    event.stopPropagation();
    handlers.open();
    return;
  }
  if (!handlers.searchOpen()) return;
  if (
    !event.altKey &&
    ((!modifier && event.key === "F3") || (modifier && matchesShortcutKey(event, "g", "KeyG")))
  ) {
    event.preventDefault();
    event.stopPropagation();
    handlers.step(event.shiftKey ? -1 : 1);
    return;
  }
  if (event.key !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  handlers.close();
}

/** Keyboard and palette entry points of thread search; returns the unsubscribe function. */
export function listenThreadSearch(
  scroller: HTMLElement,
  handlers: {
    searchOpen: () => boolean;
    open: (query?: string) => void;
    step: (delta: number) => void;
    close: () => void;
  },
): () => void {
  const onKeydown = (event: KeyboardEvent): void =>
    handleThreadSearchKeydown(event, scroller, { ...handlers, open: () => handlers.open() });
  const onSearchEvent = (event: Event): void => {
    if (!ownsThreadShortcut(scroller)) return;
    const detail = (event as CustomEvent<ThreadSearchDetail>).detail;
    handlers.open(detail?.query || undefined);
  };
  globalThis.addEventListener("keydown", onKeydown, true);
  globalThis.addEventListener(THREAD_SEARCH_EVENT, onSearchEvent);
  return () => {
    globalThis.removeEventListener("keydown", onKeydown, true);
    globalThis.removeEventListener(THREAD_SEARCH_EVENT, onSearchEvent);
  };
}
