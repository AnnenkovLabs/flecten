import { onDestroy, untrack } from "svelte";
import type { AtlasStore } from "../atlas/store.svelte";
import { fileViewer } from "../file-viewer.svelte";
import type { RunStore } from "../run.svelte";
import { settings } from "../settings.svelte";
import { hasBlockingOverlay } from "../terminal/shortcut";
import { isTerminalFocused } from "../terminal/xterm-config";
import type { Workspace } from "../workspace.svelte";
import { Dock, type DockPlace, provideDock } from "./dock.svelte";
import { dockShortcut } from "./keys";

/**
 * Ties the tab row to the window: tabs follow the project, tabs of gone things close, file links
 * open as tabs. Call while the root component is being set up; returns its key handler.
 */
export function connectDock(
  run: RunStore,
  workspace: Workspace,
  atlas: AtlasStore,
  place: DockPlace,
  /** Whether the chats are on screen, so that the tab keys mean their row. */
  keysActive: () => boolean,
): (event: KeyboardEvent) => boolean {
  const dock = provideDock(new Dock(run, workspace, atlas, place));
  fileViewer.host = (path, line) => dock.openFile(path, line);
  onDestroy(() => {
    fileViewer.host = undefined;
  });
  $effect(() => {
    const cwd = run.info?.cwd;
    if (cwd) untrack(() => workspace.enterProject(cwd));
  });
  $effect(() => {
    const modules = run.modules.state.surfaces.filter((surface) => !surface.placement);
    workspace.reconcile(
      new Set([...run.view.subagents.items, ...run.side.subagents].map((item) => item.id)),
      new Set(modules.map((item) => `${item.module}:${item.id}`)),
      dock.known(),
    );
  });
  return (event) => {
    if (!keysActive() || isTerminalFocused(event.target)) return false;
    const action = dockShortcut(event);
    if (!action) return false;
    if (hasBlockingOverlay(document, settings.open, Boolean(run.migration.snapshot))) return false;
    event.preventDefault();
    if (event.repeat) return true;
    if (action === "new") dock.newTab();
    else if (action === "close") dock.closeActive();
    else if (action === "reopen") dock.reopen();
    else dock.cycle(action === "next" ? 1 : -1);
    return true;
  };
}
