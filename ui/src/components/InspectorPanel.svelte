<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import type { ModuleSurface as ModuleSurfaceData } from "../../../shared/modules";
  import { t } from "../lib/i18n.svelte";
  import type { ModuleHarness } from "../lib/modules/harness";
  import { revealSurface } from "../lib/motion";
  import {
    clampPanelWidth,
    defaultPanelWidth,
    PANEL_MIN_WIDTH,
    PANEL_WIDTH_KEY,
    panelMaxWidth,
  } from "../lib/panel-width";
  import { readPreference } from "../lib/preference-storage";
  import type { Checkpoints } from "../lib/run/checkpoints.svelte";
  import type { SubagentView } from "../lib/run/subagents.svelte";
  import type { TerminalStore } from "../lib/terminal/store.svelte";
  import type { AgentCheckpoint, AgentInfo, DiffFile, RunAction, TabId, TerminalLine, ThreadItem } from "../lib/types";
  import type { DockSurfaceId } from "../lib/workspace.svelte";
  import type { DockSurfaceDescriptor } from "../lib/workspace-surfaces";
  import ChangesPane from "./ChangesPane.svelte";
  import HistoryPane from "./HistoryPane.svelte";
  import ModuleApprovals from "./ModuleApprovals.svelte";
  import ModuleSurface from "./ModuleSurface.svelte";
  import PullPane from "./git/PullPane.svelte";
  import RightDockBar from "./RightDockBar.svelte";
  import RightDockLauncher from "./RightDockLauncher.svelte";
  import SubagentPane from "./SubagentPane.svelte";
  import type TerminalWorkbenchComponent from "./terminal/TerminalWorkbench.svelte";

  let TerminalWorkbench = $state<typeof TerminalWorkbenchComponent | null>(null);

  interface Props {
    hidden: boolean;
    activeTab: DockSurfaceId | null;
    split: boolean;
    maximized?: boolean;
    openTabs?: readonly DockSurfaceId[];
    mountedTabs?: readonly DockSurfaceId[];
    surfaces?: readonly DockSurfaceDescriptor[];
    sessionId?: string;
    files: DiffFile[];
    focusChangePath?: string | undefined;
    terminal: TerminalLine[];
    terminals: TerminalStore;
    browser: import("../lib/browser/store.svelte").BrowserStore;
    onOpenFile?: (path: string, line?: number) => void;
    checkpoints: AgentCheckpoint[];
    checkpointStatus: Checkpoints["status"];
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
    onSelectDockTab?: (id: DockSurfaceId) => void;
    onCloseDockTab?: (id: DockSurfaceId) => void;
    onAddDockTab?: (id: DockSurfaceId) => void;
    onMoveDockTab?: (fromId: DockSurfaceId, toId: DockSurfaceId) => void;
    onToggleMaximize?: () => void;
    onCollapseDock?: () => void;
  }

  let {
    hidden,
    activeTab,
    split,
    maximized = false,
    openTabs = [],
    mountedTabs = [],
    surfaces = [],
    sessionId = "",
    files,
    focusChangePath,
    terminal,
    terminals,
    browser,
    onOpenFile,
    checkpoints,
    checkpointStatus,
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
    onSelectDockTab,
    onCloseDockTab,
    onAddDockTab,
    onMoveDockTab,
    onToggleMaximize,
    onCollapseDock,
  }: Props = $props();

  const loadBrowserPane = () => import("./browser/BrowserPane.svelte");
  let panelEl = $state<HTMLElement | null>(null);
  let changesPane: HTMLElement;
  let pullPane: HTMLElement;
  let historyPane: HTMLElement;
  let terminalPane: HTMLElement;
  let viewportWidth = $state(1480);
  let width = $state<number | null>(null);
  let dragging = $state(false);
  let drag: { startX: number; startWidth: number } | null = null;
  let wasHidden = $state(true);
  const panePositions: Record<TabId, number> = { changes: 0, pull: 0, history: 0, terminal: 0, browser: 0 };

  const maxWidth = $derived(panelMaxWidth(viewportWidth));
  const currentWidth = $derived(width ?? defaultPanelWidth(viewportWidth));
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

  function persistWidth(value: number): void {
    if (typeof localStorage === "undefined") return;
    try {
      localStorage.setItem(PANEL_WIDTH_KEY, String(value));
    } catch {
      // Storage can be unavailable in private windows; resizing still works.
    }
  }

  function paintWidth(value: number): number {
    const next = clampPanelWidth(value, viewportWidth);
    width = next;
    const parent = panelEl?.parentElement;
    if (parent) parent.style.setProperty("--panel-w", `${next}px`);
    return next;
  }

  function resetWidth(): void {
    width = null;
    panelEl?.parentElement?.style.removeProperty("--panel-w");
    if (typeof localStorage !== "undefined") localStorage.removeItem(PANEL_WIDTH_KEY);
  }

  function measuredWidth(): number {
    return Math.round(panelEl?.getBoundingClientRect().width ?? currentWidth);
  }

  function onResizePointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !panelEl || maximized) return;
    event.preventDefault();
    drag = { startX: event.clientX, startWidth: measuredWidth() };
    dragging = true;
    window.addEventListener("pointermove", onResizePointerMove);
    window.addEventListener("pointerup", onResizePointerUp);
    window.addEventListener("pointercancel", onResizePointerUp);
  }

  function onResizePointerMove(event: PointerEvent): void {
    if (!drag) return;
    paintWidth(drag.startWidth + drag.startX - event.clientX);
  }

  function onResizePointerUp(): void {
    window.removeEventListener("pointermove", onResizePointerMove);
    window.removeEventListener("pointerup", onResizePointerUp);
    window.removeEventListener("pointercancel", onResizePointerUp);
    if (!drag) return;
    drag = null;
    dragging = false;
    persistWidth(measuredWidth());
  }

  function onResizeKeydown(event: KeyboardEvent): void {
    const step = event.shiftKey ? 64 : 16;
    let next: number | null = null;
    if (event.key === "ArrowLeft") next = measuredWidth() + step;
    else if (event.key === "ArrowRight") next = measuredWidth() - step;
    else if (event.key === "Home") next = PANEL_MIN_WIDTH;
    else if (event.key === "End") next = maxWidth;
    if (next === null) return;
    event.preventDefault();
    persistWidth(paintWidth(next));
  }

  function onWindowResize(): void {
    viewportWidth = window.innerWidth;
    if (width !== null) paintWidth(width);
  }

  function paneFor(tab: DockSurfaceId | null): HTMLElement | undefined {
    if (tab === "changes") return changesPane;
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
      const top = panePositions[tab];
      if (node && node.scrollTop !== top) node.scrollTop = top;
    });
  });

  onMount(() => {
    viewportWidth = window.innerWidth;
    if (typeof localStorage !== "undefined") {
      const stored = readPreference(PANEL_WIDTH_KEY, "liquid.inspector-width");
      if (stored !== null) {
        const value = Number(stored);
        if (Number.isFinite(value)) paintWidth(value);
        else localStorage.removeItem(PANEL_WIDTH_KEY);
      }
    }
    window.addEventListener("resize", onWindowResize);
    return () => window.removeEventListener("resize", onWindowResize);
  });

  onDestroy(() => {
    window.removeEventListener("pointermove", onResizePointerMove);
    window.removeEventListener("pointerup", onResizePointerUp);
    window.removeEventListener("pointercancel", onResizePointerUp);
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
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    hidden={!split || maximized}
    class="resizer"
    class:is-active={dragging}
    role="separator"
    aria-orientation="vertical"
    aria-label={t("Panel width")}
    aria-valuemin={PANEL_MIN_WIDTH}
    aria-valuemax={maxWidth}
    aria-valuenow={currentWidth}
    aria-valuetext={t("{0} pixels", [currentWidth])}
    tabindex={hidden || !split || maximized ? -1 : 0}
    data-tooltip={t("Drag to resize. Double-click to reset.")}
    onpointerdown={onResizePointerDown}
    onkeydown={onResizeKeydown}
    ondblclick={resetWidth}
  ></div>

  {#if split && onSelectDockTab && onCloseDockTab && onAddDockTab && onMoveDockTab && onToggleMaximize && onCollapseDock}
    <RightDockBar
      {openTabs}
      {activeTab}
      {surfaces}
      {maximized}
      onSelect={onSelectDockTab}
      onClose={onCloseDockTab}
      onAdd={onAddDockTab}
      onMove={onMoveDockTab}
      {onToggleMaximize}
      onCollapse={onCollapseDock}
    />
  {/if}

  <div class="panel-body">
    {#if split && activeTab === null && onAddDockTab}
      <RightDockLauncher {surfaces} onOpen={onAddDockTab} />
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
          visible={!hidden && activeTab === "terminal"}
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

  .resizer {
    position: absolute;
    inset-block: 0;
    left: 0;
    z-index: 6;
    width: 10px;
    cursor: col-resize;
    touch-action: none;
    outline: none;
  }

  .resizer::after {
    content: "";
    position: absolute;
    inset-block: 0;
    left: 0;
    width: 2px;
    background: transparent;
    transition: background 180ms var(--ease);
  }

  .resizer:hover::after,
  .resizer:focus-visible::after,
  .resizer.is-active::after {
    background: var(--primary);
  }

  .resizer:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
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
