<script lang="ts">
  import { tick } from "svelte";
  import type { ModuleSurface as ModuleSurfaceData } from "../../../shared/modules";
  import { t } from "../lib/i18n.svelte";
  import type { ModuleHarness } from "../lib/modules/harness";
  import { revealSurface } from "../lib/motion";
  import { useDock } from "../lib/dock/dock.svelte";
  import { isItemTab } from "../lib/dock/surface-id";
  import type { Checkpoints } from "../lib/run/checkpoints.svelte";
  import type { SubagentView } from "../lib/run/subagents.svelte";
  import type { TerminalStore } from "../lib/terminal/store.svelte";
  import type { AgentCheckpoint, AgentInfo, DiffFile, RunAction, TabId, TerminalLine, ThreadItem } from "../lib/types";
  import type { DockSurfaceId } from "../lib/workspace.svelte";
  import ChangesPane from "./ChangesPane.svelte";
  import DockItem from "./dock/DockItem.svelte";
  import type GitTabComponent from "./dock/GitTab.svelte";
  import HistoryPane from "./HistoryPane.svelte";
  import ModuleApprovals from "./ModuleApprovals.svelte";
  import ModuleSurface from "./ModuleSurface.svelte";
  import PanelResizer from "./PanelResizer.svelte";
  import PullPane from "./git/PullPane.svelte";
  import RightDockBar from "./RightDockBar.svelte";
  import RightDockLauncher from "./RightDockLauncher.svelte";
  import SubagentPane from "./SubagentPane.svelte";
  import type TerminalWorkbenchComponent from "./terminal/TerminalWorkbench.svelte";

  let TerminalWorkbench = $state<typeof TerminalWorkbenchComponent | null>(null);
  let GitTab = $state<typeof GitTabComponent | null>(null);
  const dock = useDock()!;

  interface Props {
    hidden: boolean;
    activeTab: DockSurfaceId | null;
    split: boolean;
    maximized?: boolean;
    /** False while Twin, Review or another view covers the chats. */
    onScreen?: boolean;
    openTabs?: readonly DockSurfaceId[];
    mountedTabs?: readonly DockSurfaceId[];
    sessionId?: string;
    files: DiffFile[];
    focusChangePath?: string | undefined;
    terminal: TerminalLine[];
    terminals: TerminalStore;
    browser: import("../lib/browser/store.svelte").BrowserStore;
    onOpenFile?: (path: string, line?: number) => void;
    checkpoints: AgentCheckpoint[];
    checkpointStatus: Checkpoints["status"];
    otherChatOf?: (sessionId: string | undefined) => string;
    shellCheckpoints?: AgentInfo["shellCheckpoints"];
    onRestoreCheckpoint: (id: string, target: "before" | "after") => void;
    onRefreshCheckpoints: () => void;
    chats: import("svelte").Snippet;
    subagents?: readonly SubagentView[];
    subagentAction?: (agent: SubagentView) => RunAction;
    onStopSubagent?: (id: string) => void;
    moduleSurfaces?: readonly ModuleSurfaceData[];
    moduleHarness?: ModuleHarness;
    threadItems?: ThreadItem[];
  }

  let {
    hidden,
    activeTab,
    split,
    maximized = false,
    onScreen = true,
    openTabs = [],
    mountedTabs = [],
    sessionId = "",
    files,
    focusChangePath,
    terminal,
    terminals,
    browser,
    onOpenFile,
    checkpoints,
    checkpointStatus,
    otherChatOf,
    shellCheckpoints,
    onRestoreCheckpoint,
    onRefreshCheckpoints,
    chats,
    subagents = [],
    subagentAction,
    onStopSubagent,
    moduleSurfaces = [],
    moduleHarness,
    threadItems = [],
  }: Props = $props();

  const loadBrowserPane = () => import("./browser/BrowserPane.svelte");
  let panelEl = $state<HTMLElement | null>(null);
  let changesPane: HTMLElement;
  let gitPane: HTMLElement;
  let pullPane: HTMLElement;
  let historyPane: HTMLElement;
  let terminalPane: HTMLElement;
  let dragging = $state(false);
  let wasHidden = $state(true);
  const panePositions: Partial<Record<TabId, number>> = {};

  const activeSubagent = $derived(
    activeTab?.startsWith("subagent:")
      ? subagents.find((item) => item.id === activeTab.slice(9))
      : undefined,
  );
  const activeModule = $derived(
    activeTab?.startsWith("module:")
      ? moduleSurfaces.find((item) => `${item.module}:${item.id}` === activeTab.slice(7))
      : undefined,
  );
  const keepTerminalMounted = $derived(
    split
      ? openTabs.includes("terminal") && (activeTab === "terminal" || mountedTabs.includes("terminal"))
      : !hidden && activeTab === "terminal",
  );
  const keepGitMounted = $derived(
    split
      ? openTabs.includes("git") && (activeTab === "git" || mountedTabs.includes("git"))
      : !hidden && activeTab === "git",
  );

  function paneFor(tab: DockSurfaceId | null): HTMLElement | undefined {
    if (tab === "changes") return changesPane;
    if (tab === "git") return gitPane;
    if (tab === "history") return historyPane;
    if (tab === "pull") return pullPane;
    if (tab === "terminal") return terminalPane;
    return tab === "browser" ? (panelEl?.querySelector<HTMLElement>("#pane-browser") ?? undefined) : undefined;
  }

  function onPaneScroll(tab: TabId, event: Event): void {
    panePositions[tab] = (event.currentTarget as HTMLElement).scrollTop;
  }

  $effect(() => {
    const tab = activeTab;
    const isHidden = hidden;
    if (isHidden) {
      if (!wasHidden && panelEl?.contains(document.activeElement)) {
        const toggle = document.querySelector<HTMLButtonElement>("[data-right-panel-toggle]");
        toggle?.focus({ preventScroll: true });
      }
      wasHidden = true;
      return;
    }
    wasHidden = false;
    if (tab !== "changes" && tab !== "history" && tab !== "pull") return;
    void tick().then(() => {
      const node = paneFor(tab);
      const top = panePositions[tab] ?? 0;
      if (node && node.scrollTop !== top) node.scrollTop = top;
    });
  });

  let previousTab: DockSurfaceId | null = null;
  let previousSplitOpen = false;
  $effect(() => {
    const tab = hidden ? null : activeTab;
    const splitOpen = split && !hidden;
    const wasOpen = previousSplitOpen;
    const previous = previousTab;
    previousTab = tab;
    previousSplitOpen = splitOpen;
    if (!splitOpen && !tab) return;
    if (tab === previous && splitOpen === wasOpen) return;

    const docking = splitOpen && !wasOpen;
    let animation: Animation | undefined;
    let stale = false;
    void tick().then(() => {
      if (stale) return;
      const node = docking ? panelEl : paneFor(tab);
      if (node) animation = revealSurface(node, "right", docking);
    });
    return () => {
      stale = true;
      animation?.cancel();
    };
  });
  $effect(() => {
    if (keepTerminalMounted && !TerminalWorkbench) {
      void import("./terminal/TerminalWorkbench.svelte").then((m) => {
        TerminalWorkbench = m.default;
      });
    }
  });
  $effect(() => {
    if (keepGitMounted && !GitTab) {
      void import("./dock/GitTab.svelte").then((m) => {
        GitTab = m.default;
      });
    }
  });
</script>

<aside
  class="panel"
  {hidden}
  class:is-resizing={dragging}
  class:is-split={split}
  class:is-maximized={split && maximized}
  id="inspector-panel"
  inert={hidden}
  aria-label={t("Task workspace")}
  bind:this={panelEl}
>
  <PanelResizer panel={panelEl} hidden={!split || maximized} focusable={!hidden && split && !maximized} bind:dragging />

  {#if split}
    <RightDockBar />
  {/if}

  <div class="panel-body">
    {#if split && activeTab === null && !hidden}
      <RightDockLauncher embedded />
    {/if}

    <div
      class="panel-pane"
      id="pane-changes"
      role="tabpanel"
      aria-labelledby={split ? "dock-tab-changes" : "tab-changes"}
      hidden={activeTab !== "changes"}
      bind:this={changesPane}
      onscroll={(event) => onPaneScroll("changes", event)}
    >
      <ChangesPane {files} focusPath={focusChangePath} />
    </div>

    <div
      class="panel-pane embedded-pane"
      id="pane-git"
      role="tabpanel"
      aria-labelledby={split ? "dock-tab-git" : "tab-git"}
      hidden={activeTab !== "git"}
      bind:this={gitPane}
    >
      {#if keepGitMounted && GitTab}<GitTab {dock} visible={onScreen && !hidden && activeTab === "git"} />{/if}
    </div>

    {#each mountedTabs.filter(isItemTab) as id (id)}
      <div
        class="panel-pane embedded-pane"
        id={`pane-${id}`}
        role="tabpanel"
        aria-label={dock.describe(id).label}
        hidden={activeTab !== id}
      >
        <DockItem {id} {dock} visible={onScreen && !hidden && activeTab === id} />
      </div>
    {/each}

    <div class="panel-pane" id="pane-pull" role="tabpanel" aria-labelledby={split ? "dock-tab-pull" : "tab-pull"} hidden={activeTab !== "pull"} bind:this={pullPane} onscroll={(event) => onPaneScroll("pull", event)}>
      {#if activeTab === "pull" || (split && mountedTabs.includes("pull"))}<PullPane {sessionId} {onOpenFile} />{/if}
    </div>

    <div
      class="panel-pane"
      id="pane-history"
      role="tabpanel"
      aria-labelledby={split ? "dock-tab-history" : "tab-history"}
      hidden={activeTab !== "history"}
      bind:this={historyPane}
      onscroll={(event) => onPaneScroll("history", event)}
    >
      <HistoryPane
        {checkpoints}
        status={checkpointStatus}
        {otherChatOf}
        shell={shellCheckpoints}
        onRestore={onRestoreCheckpoint}
        onRefresh={onRefreshCheckpoints}
      />
    </div>

    <div
      class="panel-pane terminal-pane"
      id="pane-terminal"
      role="tabpanel"
      aria-labelledby={split ? "dock-tab-terminal" : "tab-terminal"}
      hidden={activeTab !== "terminal"}
      bind:this={terminalPane}
    >
      {#if keepTerminalMounted && TerminalWorkbench}
        <TerminalWorkbench
          store={terminals}
          visible={onScreen && !hidden && activeTab === "terminal"}
          commandLines={terminal}
          onOpenFile={onOpenFile ? (path, line) => onOpenFile(path, line) : undefined}
        />
      {/if}
    </div>

    <div class="panel-pane embedded-pane" id="pane-browser" role="tabpanel" aria-labelledby={split ? "dock-tab-browser" : "tab-browser"} hidden={activeTab !== "browser"}>
      {#if activeTab === "browser" || (split && mountedTabs.includes("browser"))}{#await loadBrowserPane() then pane}<pane.default store={browser} {sessionId} />{/await}{/if}
    </div>

    {#if activeTab === "chats"}
      {@render chats()}
    {:else if split && activeSubagent && subagentAction}
      <div class="panel-pane embedded-pane">
        <SubagentPane
          agent={activeSubagent}
          docked
          action={subagentAction(activeSubagent)}
          onStop={() => onStopSubagent?.(activeSubagent.id)}
        />
      </div>
    {:else if split && activeModule && moduleHarness}
      <div class="panel-pane embedded-pane" role="tabpanel" id={`pane-${activeTab}`} aria-labelledby={`dock-tab-${activeTab}`}>
        <ModuleApprovals items={threadItems} />
        {#key `${sessionId}:${activeModule.module}:${activeModule.id}:${activeModule.revision}`}
          <ModuleSurface surface={activeModule} {sessionId} harness={moduleHarness} />
        {/key}
      </div>
    {/if}
  </div>
</aside>

<style>
  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: clip;
    background: var(--bg);
  }

  .panel.is-split {
    background: var(--panel);
    border-left: 1px solid var(--line);
  }

  .panel.is-maximized {
    border-left: 0;
  }

  .panel.is-resizing {
    user-select: none;
  }

  .panel-body {
    display: flex;
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
  }

  .panel-pane {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
    padding-top: 16px;
  }

  .terminal-pane,
  .embedded-pane {
    padding-top: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    scrollbar-gutter: auto;
  }
</style>
