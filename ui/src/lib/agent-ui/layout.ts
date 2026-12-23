import { isDirty } from "../ide-document";
import type { AgentWindow } from "./window";

/** What the person has in front of them, so "this file" and "what I have open" mean something. */
export function layout(win: AgentWindow, sessionId: string): Record<string, unknown> {
  const { run, workspace, atlas, shell, settings, files } = win;
  const view = shell.view();
  const ide = run.ide;
  const split = shell.split();
  const file = files.current;
  const page = atlas.doc;
  const tab = (path: string | null) =>
    path && ide.cursor?.path === path ? { line: ide.cursor.line } : {};
  return {
    chat: {
      chatId: run.activeTask,
      title: run.title,
      yours: run.activeTask === sessionId,
      running: run.busy,
    },
    project: run.info?.cwd ?? "",
    screen: view,
    sidebar: shell.sidebarOpen() ? "open" : "hidden",
    ...(view === "agent"
      ? {
          splitView: split,
          sidePanel: shell.sidePanel() ?? "none",
          mainArea: split ? "thread" : workspace.surface,
          dock: split
            ? {
                open: workspace.dockOpen,
                activeTab: workspace.activeDockTab ?? "none",
                tabs: [...workspace.dockTabs],
              }
            : "none",
          terminalDrawer: shell.terminalDrawer(),
        }
      : {}),
    ...(file ? { fileViewer: { path: file.path, ...(file.line ? { line: file.line } : {}) } } : {}),
    ...(ide.tabs.length
      ? {
          editor: {
            visible: view === "ide",
            ...(ide.activePath
              ? { activeFile: { path: ide.activePath, ...tab(ide.activePath) } }
              : {}),
            ...(ide.context.selection ? { selection: ide.context.selection.source } : {}),
            openTabs: ide.tabs.map((document) => ({
              path: document.path,
              unsaved: isDirty(document),
            })),
          },
        }
      : {}),
    ...(view === "atlas"
      ? {
          atlas: {
            view: atlas.view,
            ...(atlas.board ? { board: atlas.board } : {}),
            ...(page ? { page: page.disk.path, unsaved: page.dirty } : {}),
          },
        }
      : {}),
    settings: settings.open
      ? { open: true, page: settings.activeSection, unsaved: settings.dirty }
      : { open: false },
  };
}
