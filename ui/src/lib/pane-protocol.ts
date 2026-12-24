import type { BrowserCommand, BrowserEvent } from "../../../shared/browser";
import type { BrowserLibraryCommand } from "../../../shared/browser-library";
import type { IdeTerminalCommand, TerminalStreamEvent } from "../../../shared/terminal";

/** What flows between the window and the runtime for the panes that stream. */
export type PaneEvent =
  | { type: "terminal.event"; event: TerminalStreamEvent }
  | { type: "browser.event"; event: BrowserEvent };

export type PaneCommand =
  | IdeTerminalCommand
  | (BrowserCommand & { type: "browser" } & ({ requestId: string } | { noReply: true }))
  | (BrowserLibraryCommand & { type: "browser.library"; requestId: string });

export interface PaneAnswer {
  terminal?: unknown;
  browser?: unknown;
  library?: unknown;
}
