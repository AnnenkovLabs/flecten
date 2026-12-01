export type TerminalShortcutAction = "toggle" | "new";

export const TERMINAL_DOCK_HEIGHT_KEY = "flecten.terminal.dock-height";
export const DEFAULT_TERMINAL_DOCK_HEIGHT = 260;
export const MIN_TERMINAL_DOCK_HEIGHT = 140;
export const MAX_TERMINAL_DOCK_HEIGHT = 560;

/**
 * Recognizes Ctrl+` (or Cmd+`) and Ctrl+Shift+` (or Cmd+Shift+`) by physical key code
 * so the shortcut works identically across non-Latin keyboard layouts.
 */
export function terminalShortcut(
  event: Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "code">,
): TerminalShortcutAction | null {
  if (event.altKey || (!event.ctrlKey && !event.metaKey)) return null;
  if (event.code !== "Backquote") return null;
  return event.shiftKey ? "new" : "toggle";
}

/**
 * Returns true when a blocking overlay, modal dialog, settings view, or non-tooltip
 * popover is open and should suppress workspace terminal shortcuts.
 */
export function hasBlockingOverlay(
  root: Pick<Document, "querySelector"> | null | undefined,
  settingsOpen: boolean,
  migrationActive: boolean,
): boolean {
  if (settingsOpen || migrationActive) return true;
  if (!root) return false;
  return root.querySelector('dialog[open], :popover-open:not([role="tooltip"])') !== null;
}

export function maxTerminalDockHeight(viewportHeight: number): number {
  if (!Number.isFinite(viewportHeight) || viewportHeight <= 0) return MAX_TERMINAL_DOCK_HEIGHT;
  return Math.max(
    MIN_TERMINAL_DOCK_HEIGHT,
    Math.min(MAX_TERMINAL_DOCK_HEIGHT, Math.round(viewportHeight * 0.65)),
  );
}

export function clampTerminalDockHeight(value: number, viewportHeight: number): number {
  const max = maxTerminalDockHeight(viewportHeight);
  if (!Number.isFinite(value)) return Math.min(max, DEFAULT_TERMINAL_DOCK_HEIGHT);
  return Math.round(Math.max(MIN_TERMINAL_DOCK_HEIGHT, Math.min(max, value)));
}
