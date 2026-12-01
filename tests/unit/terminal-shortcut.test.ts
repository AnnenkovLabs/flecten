import { describe, expect, test } from "bun:test";
import {
  clampTerminalDockHeight,
  DEFAULT_TERMINAL_DOCK_HEIGHT,
  hasBlockingOverlay,
  MAX_TERMINAL_DOCK_HEIGHT,
  MIN_TERMINAL_DOCK_HEIGHT,
  maxTerminalDockHeight,
  terminalShortcut,
} from "../../ui/src/lib/terminal/shortcut";

describe("terminalShortcut", () => {
  test("recognizes Ctrl+Backquote and Cmd+Backquote regardless of keyboard layout", () => {
    expect(
      terminalShortcut({
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        code: "Backquote",
      }),
    ).toBe("toggle");

    expect(
      terminalShortcut({
        ctrlKey: false,
        metaKey: true,
        altKey: false,
        shiftKey: false,
        code: "Backquote",
      }),
    ).toBe("toggle");
  });

  test("recognizes Ctrl+Shift+Backquote for creating a new terminal", () => {
    expect(
      terminalShortcut({
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        shiftKey: true,
        code: "Backquote",
      }),
    ).toBe("new");
  });

  test("ignores plain backquote, Alt combinations, and unrelated keys", () => {
    expect(
      terminalShortcut({
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        code: "Backquote",
      }),
    ).toBeNull();

    expect(
      terminalShortcut({
        ctrlKey: true,
        metaKey: false,
        altKey: true,
        shiftKey: false,
        code: "Backquote",
      }),
    ).toBeNull();

    expect(
      terminalShortcut({
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        code: "KeyB",
      }),
    ).toBeNull();
  });
});

describe("hasBlockingOverlay", () => {
  test("blocks when settings or migration is active", () => {
    const emptyDoc = { querySelector: () => null };
    expect(hasBlockingOverlay(emptyDoc, true, false)).toBe(true);
    expect(hasBlockingOverlay(emptyDoc, false, true)).toBe(true);
    expect(hasBlockingOverlay(emptyDoc, false, false)).toBe(false);
  });

  test("queries for open dialogs and non-tooltip popovers", () => {
    let seenSelector = "";
    const docWithDialog = {
      querySelector(selector: string) {
        seenSelector = selector;
        return {} as Element;
      },
    };
    expect(hasBlockingOverlay(docWithDialog, false, false)).toBe(true);
    expect(seenSelector).toBe('dialog[open], :popover-open:not([role="tooltip"])');
  });
});

describe("clampTerminalDockHeight", () => {
  test("clamps within viewport bounds and falls back on non-finite values", () => {
    expect(maxTerminalDockHeight(640)).toBe(416);
    expect(maxTerminalDockHeight(1200)).toBe(MAX_TERMINAL_DOCK_HEIGHT);
    expect(clampTerminalDockHeight(80, 940)).toBe(MIN_TERMINAL_DOCK_HEIGHT);
    expect(clampTerminalDockHeight(900, 640)).toBe(416);
    expect(clampTerminalDockHeight(Number.NaN, 940)).toBe(DEFAULT_TERMINAL_DOCK_HEIGHT);
  });
});
