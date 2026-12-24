import type { AgentUiAction } from "../../../../shared/agent-ui";
import { addComposerText, composerTaskKey } from "../composer/drafts.svelte";
import { appearanceState, changeAppearance } from "./appearance";
import { layout } from "./layout";
import { closePane, openChat, openPane, openSettings } from "./navigate";
import type { AgentWindow } from "./window";

/** These move the focus or what the person reads, so they wait for the person and their chat. */
const MOVES_VIEW: ReadonlySet<AgentUiAction["kind"]> = new Set([
  "pane.open",
  "pane.close",
  "chat.open",
  "settings.open",
]);

/**
 * Runs one action in this window. A thrown error is the reason it was refused; `undefined`
 * means this window cannot do it at all and another one may answer.
 */
export async function runAgentAction(
  win: AgentWindow,
  sessionId: string,
  action: AgentUiAction,
): Promise<Record<string, unknown> | undefined> {
  if (MOVES_VIEW.has(action.kind)) {
    const blocked = win.shell.blocked();
    if (blocked) throw new Error(blocked);
    if (win.typing())
      throw new Error("The person is typing in a text field. Try again when they have finished.");
    if (win.run.activeTask !== sessionId)
      throw new Error(
        "The person is looking at another chat. Tell them what to open, or use notify_user.",
      );
  }
  switch (action.kind) {
    case "layout":
      return layout(win, sessionId);
    case "pane.open":
      await openPane(win, action);
      return layout(win, sessionId);
    case "pane.close":
      return { closed: await closePane(win), ...layout(win, sessionId) };
    case "sidebar":
      if (win.shell.sidebarOpen() !== action.open) win.shell.toggleSidebar();
      return { sidebar: win.shell.sidebarOpen() ? "open" : "hidden" };
    case "chat.open":
      await openChat(win, action.sessionId, action.place);
      return layout(win, sessionId);
    case "settings.open":
      await openSettings(win, action.page);
      return { settings: { open: true, page: action.page ?? win.settings.activeSection } };
    case "appearance.read":
      return appearanceState();
    case "appearance.change":
      return changeAppearance(action);
    case "notify": {
      const desktop = win.desktop();
      if (!desktop?.notify) return undefined;
      const onThisChat =
        win.focused() &&
        win.run.activeTask === sessionId &&
        win.shell.view() === "agent" &&
        !win.shell.sidePanel() &&
        !win.settings.open;
      if (onThisChat) return { shown: false };
      const chat = win.run.sessions.find((session) => session.id === sessionId);
      await desktop.notify({
        title: chat?.title || action.title,
        body: action.message,
        sessionId,
      });
      return { shown: true };
    }
    case "draft": {
      const onScreen = win.run.activeTask === sessionId;
      // A window on another project keeps drafts under that project, so it leaves this one alone.
      if (!onScreen && !win.run.sessions.some((session) => session.id === sessionId))
        return undefined;
      if (onScreen && win.typing())
        throw new Error("The person is typing in a text field. Try again when they have finished.");
      return { draft: addComposerText(action.text, composerTaskKey(sessionId)) };
    }
    case "reveal": {
      const reveal = win.desktop()?.revealPath;
      if (!reveal) return undefined;
      await reveal(action.path);
      return { revealed: action.path };
    }
    case "editor": {
      const open = win.desktop()?.openInEditor;
      if (!open) return undefined;
      return { editor: (await open(action.path, action.line)).editor };
    }
  }
}
