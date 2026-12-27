import { Unicode11Addon } from "@xterm/addon-unicode11";
import type { Terminal } from "@xterm/xterm";
import { copyText } from "../clipboard.svelte";
import { openExternal } from "../desktop";
import { osc52Text, plainPaste } from "./xterm-config";

/** What a terminal on screen does beyond xterm itself. `shown` says the replayed output is past. */
export function attachTerminalExtras(
  terminal: Terminal,
  host: HTMLElement,
  shown: () => boolean,
): () => void {
  // Without these tables an emoji is narrower here than for the program that drew it.
  terminal.loadAddon(new Unicode11Addon());
  terminal.unicode.activeVersion = "11";

  // Ahead of xterm, for the pastes the system menu and the desktop shell make.
  const onPaste = (event: ClipboardEvent): void => {
    const text = event.clipboardData?.getData("text/plain") ?? "";
    if (plainPaste(text) === text) return;
    event.preventDefault();
    event.stopPropagation();
    terminal.paste(plainPaste(text));
  };
  host.addEventListener("paste", onPaste, true);

  // Links a program names itself (OSC 8) open the way the found ones do.
  terminal.options.linkHandler = {
    activate: (event, url) => {
      if (event.ctrlKey || event.metaKey) void openExternal(url).catch(() => undefined);
    },
  };

  // A program may write the clipboard from the terminal the person types in, and never read it.
  const clipboard = terminal.parser.registerOscHandler(52, (data) => {
    const focused = shown() && document.activeElement === terminal.textarea;
    const text = focused ? osc52Text(data) : null;
    if (text) void copyText(text);
    return true;
  });

  return () => {
    host.removeEventListener("paste", onPaste, true);
    clipboard.dispose();
  };
}
