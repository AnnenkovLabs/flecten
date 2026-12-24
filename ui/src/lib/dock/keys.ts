import { macPlatform } from "../platform";
import { matchesShortcutKey } from "../thread-shortcuts";

export type DockShortcut = "new" | "close" | "reopen" | "next" | "previous";

/**
 * The browser keys of the tab row. Letters match by physical key on other layouts, and on a Mac
 * only Cmd counts, so that Ctrl keeps editing text.
 */
export function dockShortcut(event: KeyboardEvent, mac = macPlatform): DockShortcut | null {
  if (event.altKey) return null;
  if (event.key === "Tab") {
    if (!event.ctrlKey || event.metaKey) return null;
    return event.shiftKey ? "previous" : "next";
  }
  if (!(mac ? event.metaKey : event.ctrlKey)) return null;
  if (matchesShortcutKey(event, "t", "KeyT")) return event.shiftKey ? "reopen" : "new";
  if (event.shiftKey) return null;
  if (matchesShortcutKey(event, "p", "KeyP")) return "new";
  return matchesShortcutKey(event, "w", "KeyW") ? "close" : null;
}
