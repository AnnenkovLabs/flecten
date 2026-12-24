import type { AgentUiAction, AgentUiPane } from "../../../../shared/agent-ui";
import { atlasTab, type ItemTab } from "../dock/surface-id";
import { SETTINGS_SECTIONS, type SettingsSectionId } from "../settings/sections";
import type { AgentWindow } from "./window";

type OpenPane = Extract<AgentUiAction, { kind: "pane.open" }>;

const NOT_ON_PHONE: ReadonlySet<AgentUiPane> = new Set(["terminal", "ide", "twin", "browser"]);

/** The file viewer only reads and can always close; settings with edits may not. */
function clearOverlays(win: AgentWindow): void {
  if (win.settings.open) {
    if (win.settings.dirty)
      throw new Error(
        "Settings are open with unsaved changes. Ask the person to save or discard them first.",
      );
    win.settings.close();
  }
  win.files.close();
}

async function show(win: AgentWindow, view: "agent" | "ide" | "atlas"): Promise<void> {
  if (await win.shell.show(view)) return;
  throw new Error("The open Atlas page could not be saved, so the window stayed where it is.");
}

function openTab(win: AgentWindow, tab: ItemTab): void {
  win.shell.setSidePanel(null);
  win.workspace.openInDock(tab);
}

async function findEntry(atlas: AgentWindow["atlas"], path: string) {
  if (Object.keys(atlas.trees).length === 0) await atlas.load();
  for (const space of atlas.spaces) {
    const entry = atlas.entries(space).find((candidate) => candidate.path === path);
    if (entry) return { entry, space };
  }
  throw new Error(`Atlas has no page or board at ${path}.`);
}

function subagentSurface(win: AgentWindow, id: string | undefined) {
  const agent = win.run.view.subagents.items.find((item) => item.id === id);
  return agent ? (`subagent:${agent.id}` as const) : undefined;
}

export async function openPane(win: AgentWindow, action: OpenPane): Promise<void> {
  const { pane, path, line, id } = action;
  const { shell, run, atlas, files } = win;
  if (shell.phone() && NOT_ON_PHONE.has(pane))
    throw new Error(`The ${pane} pane does not exist on a phone.`);
  if (pane === "file" && !path) throw new Error("Give the path of the file to show.");
  const subagent = pane === "subagent" ? subagentSurface(win, id) : undefined;
  if (pane === "subagent" && !subagent)
    throw new Error(
      `This chat has no subagent with that id. Subagents: ${run.view.subagents.items.map((item) => item.id).join(", ") || "none"}.`,
    );
  const pull = pane === "pull" && id !== undefined ? Number(id) : undefined;
  if (pull !== undefined && !(Number.isInteger(pull) && pull > 0))
    throw new Error("The id of a pull request pane is the pull request number.");
  if (pane === "terminal" && id !== undefined && !run.terminals.tabs.some((tab) => tab.id === id))
    throw new Error("There is no terminal tab with that id.");
  const lines = shell.view() === "lines";
  if (lines && pane !== "file")
    throw new Error("The Lines screen has no panes besides the file viewer.");
  clearOverlays(win);
  switch (pane) {
    case "file": {
      // In the editor the file may hold unsaved text, which the read-only viewer would not show.
      if (shell.view() === "ide" && path) return openInEditor(win, path, line);
      if (!lines) await show(win, "agent");
      if (!lines && shell.split()) {
        await openInEditor(win, path as string, line);
        return openTab(win, `file:${path}`);
      }
      await files.open(path as string, line);
      if (files.current?.error) throw new Error(files.current.error);
      return;
    }
    case "ide":
      await show(win, "ide");
      if (path) await openInEditor(win, path, line);
      return;
    case "atlas":
    case "kanban": {
      // Beside the conversation when the window is split, unless the Atlas screen is already open.
      if (path && shell.view() !== "atlas" && shell.split()) {
        const { entry, space } = await findEntry(atlas, path);
        if (entry.kind !== "folder") {
          await show(win, "agent");
          return openTab(win, atlasTab(space, path));
        }
      }
      await show(win, "atlas");
      if (atlas.doc?.dirty && !(await atlas.doc.flush()))
        throw new Error("The open Atlas page could not be saved, so it stays open.");
      if (!path) {
        if (pane === "kanban") await atlas.openBoards();
        return;
      }
      const { entry, space } = await findEntry(atlas, path);
      return atlas.open(entry, space);
    }
    case "review":
    case "twin":
      await show(win, "agent");
      shell.setSidePanel(pane);
      return;
    default: {
      await show(win, "agent");
      shell.setSidePanel(null);
      if (pane === "terminal") {
        if (id !== undefined) run.terminals.select(id);
        if (shell.startScreen()) return shell.setTerminalDrawer(true);
        return shell.selectSurface("terminal");
      }
      if (shell.startScreen())
        throw new Error(`This chat is empty, so it has no ${pane} pane yet.`);
      if (pull !== undefined) return shell.openPull(pull);
      return shell.selectSurface(subagent ?? (pane as "changes" | "history" | "pull" | "browser"));
    }
  }
}

async function openInEditor(win: AgentWindow, path: string, line = 1): Promise<void> {
  await win.run.ide.openAt(path, line);
  const document = win.run.ide.tabs.find((tab) => tab.path === path);
  if (document?.error && !document.file) throw new Error(document.error);
}

/** Closes the one thing in front. Nothing here ends a process or drops an edit. */
export async function closePane(win: AgentWindow): Promise<string> {
  const { shell, workspace, settings, files } = win;
  if (files.current) {
    files.close();
    return "file viewer";
  }
  if (settings.open) {
    clearOverlays(win);
    return "settings";
  }
  const view = shell.view();
  if (view === "lines") throw new Error("No pane is open on the Lines screen.");
  if (view !== "agent") {
    await show(win, "agent");
    return view;
  }
  const panel = shell.sidePanel();
  if (panel) {
    shell.setSidePanel(null);
    return panel;
  }
  if (shell.split() && workspace.dockOpen && workspace.activeDockTab) {
    const tab = workspace.activeDockTab;
    workspace.closeDockTab(tab);
    return tab;
  }
  if (!shell.split() && workspace.surface !== "thread") {
    const surface = workspace.surface;
    shell.selectSurface("thread");
    return surface;
  }
  if (shell.terminalDrawer()) {
    shell.setTerminalDrawer(false);
    return "terminal drawer";
  }
  throw new Error("No pane is open.");
}

export async function openChat(
  win: AgentWindow,
  chatId: string,
  place: "main" | "split",
): Promise<void> {
  const { run, shell, workspace } = win;
  const subagent = place === "split" ? subagentSurface(win, chatId) : undefined;
  if (!subagent) {
    const known = () => run.sessions.some((session) => session.id === chatId);
    if (chatId !== run.activeTask && !known()) await run.refreshSessions();
    if (chatId !== run.activeTask && !known())
      throw new Error("This project has no chat with that id.");
  }
  if (place === "split") {
    if (chatId === run.activeTask)
      throw new Error("That chat is the conversation itself, so it cannot also stand beside it.");
    if (!shell.canSplit()) throw new Error("The window is too narrow for split view.");
    clearOverlays(win);
    await show(win, "agent");
    shell.setSidePanel(null);
    workspace.setLayout("split");
    workspace.openInDock(subagent ?? `chat:${chatId}`);
    return;
  }
  clearOverlays(win);
  await show(win, "agent");
  shell.setSidePanel(null);
  workspace.select("thread");
  await run.selectTask(chatId);
  if (run.activeTask !== chatId) throw new Error("The chat could not be opened.");
}

export async function openSettings(
  win: AgentWindow,
  page: SettingsSectionId | undefined,
): Promise<void> {
  if (page && !SETTINGS_SECTIONS.some((section) => section.id === page))
    throw new Error(`This window has no settings page "${page}".`);
  win.files.close();
  if (!win.settings.open) return win.settings.openPanel(page);
  if (page) win.settings.requestedSection = page;
}
