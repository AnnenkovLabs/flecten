import type { AtlasStore } from "../atlas/store.svelte";
import type { DesktopBridge } from "../desktop";
import type { FileViewer } from "../file-viewer.svelte";
import type { RunStore } from "../run.svelte";
import type { SettingsStore } from "../settings.svelte";
import type { Workspace, WorkspaceSurface } from "../workspace.svelte";

export type AppView = "agent" | "ide" | "atlas" | "lines" | "flamewake";
export type SidePanel = "twin" | "review" | null;

/** The parts of the window an agent may move; `App.svelte` owns them. */
export interface AppShell {
  view(): AppView;
  /** False when an open Atlas page could not be saved, so nothing moved. */
  show(view: "agent" | "ide" | "atlas"): Promise<boolean>;
  sidePanel(): SidePanel;
  setSidePanel(panel: SidePanel): void;
  sidebarOpen(): boolean;
  toggleSidebar(): void;
  split(): boolean;
  canSplit(): boolean;
  /** An empty chat shows the start screen, which has no panels. */
  startScreen(): boolean;
  terminalDrawer(): boolean;
  setTerminalDrawer(open: boolean): void;
  selectSurface(surface: WorkspaceSurface): void;
  openPull(number: number): void;
  /** Why the window cannot be moved at all, such as onboarding on screen. */
  blocked(): string | null;
  phone(): boolean;
}

export interface AgentWindow {
  run: RunStore;
  workspace: Workspace;
  atlas: AtlasStore;
  shell: AppShell;
  settings: SettingsStore;
  files: FileViewer;
  desktop(): DesktopBridge | undefined;
  /** True while the person is writing in a text field. */
  typing(): boolean;
  focused(): boolean;
}
