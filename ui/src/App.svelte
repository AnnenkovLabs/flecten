<script lang="ts">
  import { t } from "./lib/i18n.svelte";
  import { onDestroy, onMount, setContext } from "svelte";
  import GooFilters from "./components/GooFilters.svelte";
  import ServiceRecovery from "./components/ServiceRecovery.svelte";
  import TooltipLayer from "./components/controls/TooltipLayer.svelte";
  import MainHeader from "./components/MainHeader.svelte";
  import AgentChats from "./components/AgentChats.svelte";
  import InspectorPanel from "./components/InspectorPanel.svelte";
  import MainPane from "./components/MainPane.svelte";
  import RestoreDialog from "./components/RestoreDialog.svelte";
  import ExtensionRequests from "./components/settings/ExtensionRequests.svelte";
  import ProjectNavigation from "./components/ProjectNavigation.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import Toast from "./components/Toast.svelte";
  import SkillCardsWindow from "./components/skills/SkillCardsWindow.svelte";
  import SubagentPane from "./components/SubagentPane.svelte";
  import ModuleSurface from "./components/ModuleSurface.svelte";
  import ModuleApprovals from "./components/ModuleApprovals.svelte";
  import ModuleInterfaceHost from "./components/ModuleInterfaceHost.svelte";
  import TerminalDrawer from "./components/terminal/TerminalDrawer.svelte";
  import WorkspacePanels from "./components/WorkspacePanels.svelte";
  import type FileViewerComponent from "./components/FileViewer.svelte";
  import type SettingsModalComponent from "./components/SettingsModal.svelte";
  import type StorageMigrationComponent from "./components/StorageMigration.svelte";
  import type OnboardingModalComponent from "./components/onboarding/OnboardingModal.svelte";
  import type IdePaneComponent from "./components/ide/IdePane.svelte";
  import { createKanbanRuntime } from "./lib/kanban/host";
  import { createReviewRuntime } from "./lib/review/host";
  import { moduleHarness } from "./lib/modules/harness";
  import { OPEN_SUBAGENT } from "./lib/run/intents";
  import { chooseProject, pasteImage, pickAttachments } from "./lib/desktop";
  import { exportThreadMarkdown } from "./lib/export-thread";
  import { windowTitle } from "./lib/format";
  import { recentSessionProjects } from "./lib/new-session";
  import { isModifier } from "./lib/platform";
  import { RunStore } from "./lib/run.svelte";
  import { settings } from "./lib/settings.svelte";
  import { toast } from "./lib/toast.svelte";
  import { canSplitWorkspace, Workspace, WORKSPACE_DOCK_KEY, WORKSPACE_LAYOUT_EVENT, WORKSPACE_LAYOUT_KEY, type WorkspaceLayout } from "./lib/workspace.svelte";
  import { buildDockSurfaces } from "./lib/workspace-surfaces";
  import type { TabId } from "./lib/types";
  import { MODEL_PICKER_EVENT, requestThreadSearch } from "./lib/ui-polish";
  import { fileViewer } from "./lib/file-viewer.svelte";
  import type { SummaryDestination } from "./lib/markdown/summary-navigation";
  import { twinPowerContext } from "./lib/twin/context";
  import { readPreference } from "./lib/preference-storage";
  import { revealWhenShown } from "./lib/motion";
  import { conversationLiveState } from "./lib/run/worker-mirrors";
  import { trackAppScreen, trackSlashCommand } from "./lib/telemetry";
  import { hasBlockingOverlay, terminalShortcut, type TerminalShortcutAction } from "./lib/terminal/shortcut";
  import { isTerminalFocused } from "./lib/terminal/xterm-config";

  const run = new RunStore();
  setContext(twinPowerContext, () => run.twin.power);
  const harness = moduleHarness(run);
  const conversationLive = $derived(conversationLiveState(run.view));
  const composer = $derived({
    context: run.contextView,
    commands: run.commands,
    providers: run.info?.providers ?? [],
    provider: run.provider,
    model: run.model,
    reasoning: run.reasoning,
    difficulty: run.difficulty,
    variant: run.variant,
  });
  const startScreen = $derived(run.view.thread.items.length === 0 && !run.view.live);
  const tasks = $derived(
    run.sessions.map((session) => ({
      id: session.id,
      title: session.title,
      project: run.project,
      status: run.statusOf(session),
      updatedAt: session.updatedAt,
      ...(session.messageCount === undefined ? {} : { messageCount: session.messageCount }),
      ...(session.tokens === undefined ? {} : { tokens: session.tokens }),
    })),
  );
  const recentProjects = $derived(recentSessionProjects(run.projects, run.project && run.info?.cwd ? run.info.cwd : null));

  async function switchProject(target: string | null | "pick"): Promise<void> {
    if (run.ide.dirty) { toast.show(t("Save or close modified files in the IDE before switching projects")); return; }
    const desktop = window.desktop;
    if (target === "pick" ? !desktop?.chooseProject : !desktop?.selectProject) { toast.show(t("Folder selection is available in the app")); return; }
    try {
      if (target === "pick") await chooseProject();
      else await desktop?.selectProject?.(target);
    } catch (error) { toast.error(error instanceof Error ? error.message : String(error)); }
  }

  let sidebarHidden = $state(false);
  let sidePanel = $state<"twin" | "kanban" | "review" | null>(null);
  const twinOpen = $derived(sidePanel === "twin");
  const kanbanOpen = $derived(sidePanel === "kanban");
  const reviewOpen = $derived(sidePanel === "review");
  let terminalDockOpen = $state(false);
  let mode = $state<"agent" | "ide">("agent");
  let ideExplorerHidden = $state(false);
  let ideEntered = $state(false);
  function setMode(next: "agent" | "ide"): void {
    sidePanel = null;
    mode = next;
    if (next === "ide") ideEntered = true;
  }
  const showChat = (id?: string): void => { if (id) selectTask(id); else { sidePanel = null; workspace.select("thread"); } };
  const kanban = createKanbanRuntime(run, showChat);
  const review = createReviewRuntime(run, showChat);
  const workspace = new Workspace();
  const topModuleSurfaces = $derived(run.modules.state.surfaces.filter((s) => !s.placement));
  const dockSurfaces = $derived(
    buildDockSurfaces({
      changes: run.view.thread.changeFiles.length,
      checkpoints: run.checkpoints.list.length,
      subagents: run.view.subagents.items,
      moduleSurfaces: topModuleSurfaces,
    }),
  );
  let viewportWidth = $state(1480);
  const sidebarWidth = $derived(sidebarHidden ? 0 : viewportWidth <= 1220 ? 250 : Math.max(270, Math.min(300, viewportWidth * 0.18)));
  const canSplit = $derived(canSplitWorkspace(viewportWidth, sidebarWidth));
  const splitMode = $derived(canSplit && workspace.layout === "split" && !startScreen);
  const dockOpen = $derived(splitMode && workspace.dockOpen);
  const dockMaximized = $derived(dockOpen && workspace.dockMaximized && workspace.activeDockTab !== null);
  const selectedSubagent = $derived(!splitMode ? run.view.subagents.items.find((item) => workspace.surface === `subagent:${item.id}`) : undefined);
  const selectedModule = $derived(!splitMode ? topModuleSurfaces.find((item) => workspace.surface === `module:${item.module}:${item.id}`) : undefined);
  const showPanel = $derived(splitMode ? dockOpen : (!selectedSubagent && !selectedModule && !startScreen && workspace.surface !== "thread"));
  const showThread = $derived(startScreen || (splitMode ? !dockMaximized : workspace.surface === "thread"));
  const activeInspectorTab = $derived(splitMode ? workspace.activeDockTab : workspace.surface === "chats" ? "chats" : workspace.panel);
  const agentTerminalVisible = $derived(sidePanel === null && !startScreen && (splitMode ? dockOpen && workspace.activeDockTab === "terminal" : !selectedSubagent && !selectedModule && workspace.surface === "terminal"));
  const showTerminalDrawer = $derived(mode === "agent" && !kanbanOpen && !reviewOpen && terminalDockOpen && !agentTerminalVisible);
  let focusToken = $state(0);
  let onboardingDone = $state(false);
  const showOnboarding = $derived(settings.onboardingOpen || (Boolean(run.info?.onboardingRequired) && !run.migration.snapshot && !onboardingDone));
  let IdePane = $state<typeof IdePaneComponent | null>(null);
  let SettingsModal = $state<typeof SettingsModalComponent | null>(null);
  let FileViewer = $state<typeof FileViewerComponent | null>(null);
  let StorageMigration = $state<typeof StorageMigrationComponent | null>(null);
  let OnboardingModal = $state<typeof OnboardingModalComponent | null>(null);
  $effect(() => { if (ideEntered && !IdePane) void import("./components/ide/IdePane.svelte").then((m) => (IdePane = m.default)); });
  $effect(() => { if (settings.open && !SettingsModal) void import("./components/SettingsModal.svelte").then((m) => (SettingsModal = m.default)); });
  $effect(() => { if (fileViewer.current && !FileViewer) void import("./components/FileViewer.svelte").then((m) => (FileViewer = m.default)); });
  $effect(() => { if (run.migration.snapshot && !StorageMigration) void import("./components/StorageMigration.svelte").then((m) => (StorageMigration = m.default)); });
  $effect(() => { if (showOnboarding && !OnboardingModal) void import("./components/onboarding/OnboardingModal.svelte").then((m) => (OnboardingModal = m.default)); });

  function toggleSidebar(): void {
    if (mode === "ide") ideExplorerHidden = !ideExplorerHidden;
    else sidebarHidden = !sidebarHidden;
  }
  function selectSurface(surface: Parameters<Workspace["select"]>[0]): void {
    if (surface === "terminal") terminalDockOpen = false;
    workspace.select(surface, splitMode);
  }
  let focusChangePath = $state<string | undefined>(undefined);
  const openPanel = (tab: TabId): void => selectSurface(tab);
  const openChanges = (path?: string): void => { focusChangePath = path; openPanel("changes"); };
  function handleTerminalShortcut(action: TerminalShortcutAction): void {
    if (splitMode) {
      terminalDockOpen = false;
      if (action === "toggle") workspace.toggleDockSurface("terminal");
      else { workspace.openInDock("terminal"); void run.terminals.create(); }
      return;
    }
    if (agentTerminalVisible) {
      if (action === "toggle") { workspace.select("thread"); terminalDockOpen = false; }
      else void run.terminals.create();
      return;
    }
    if (action === "toggle") terminalDockOpen = !terminalDockOpen;
    else { terminalDockOpen = true; void run.terminals.create(); }
  }
  function navigateSummary(destination: SummaryDestination): void {
    switch (destination.kind) {
      case "settings": void settings.openPanel(destination.section); break;
      case "panel": selectSurface(destination.panel); break;
      case "file": void fileViewer.open(destination.path, destination.line); break;
      case "models": window.dispatchEvent(new CustomEvent(MODEL_PICKER_EVENT, { detail: { query: "" } })); break;
    }
  }
  function newTask(): void {
    sidePanel = null;
    workspace.select("thread");
    run.newTask();
    focusToken += 1;
  }

  const taskVisible = (origin: typeof mode = "agent") => origin === mode && sidePanel === null && !startScreen &&
    (mode === "agent" ? showThread : !!document.getElementById("ide-agent")) && !showOnboarding &&
    !fileViewer.current && !hasBlockingOverlay(document, settings.open, Boolean(run.migration.snapshot));
  const threadTarget = (target: EventTarget | null) => target === document.body ||
    (target instanceof Element && target.closest(".thread-surface:not([hidden]), .main-head"));
  function handleCommand(name: string, args: string): void {
    trackSlashCommand(name === "rewind" ? "checkpoints" : name === "find" ? "search" : name);
    switch (name) {
      case "undo": case "redo": void run.checkpoints[name](taskVisible.bind(null, mode)); break;
      case "rewind": openPanel("history"); void run.checkpoints.refresh(); break;
      case "terminal": if (startScreen) terminalDockOpen = true; else openPanel("terminal"); break;
      case "new": newTask(); break;
      case "permissions": void settings.openPanel("permissions"); break;
      case "export": exportThreadMarkdown(run.title || run.project, run.view.thread.items); break;
      case "model": window.dispatchEvent(new CustomEvent(MODEL_PICKER_EVENT, { detail: { query: args } })); break;
      case "compact": void run.task.compact(args || undefined); break;
      case "find":
        if (startScreen) toast.show(t("Open a chat to search it."));
        else requestThreadSearch(args);
        break;
      case "continue": run.continue(); break;
    }
  }
  function selectTask(id: string): void {
    sidePanel = null;
    workspace.select("thread");
    void run.selectTask(id);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (run.migration.snapshot || showOnboarding) return;
    const termAction = mode === "agent" && !kanbanOpen && !reviewOpen && !event.defaultPrevented ? terminalShortcut(event) : null;
    if (termAction) {
      if (hasBlockingOverlay(document, settings.open, Boolean(run.migration.snapshot))) return;
      event.preventDefault();
      if (!event.repeat) handleTerminalShortcut(termAction);
      return;
    }
    if (isTerminalFocused(event.target)) return;
    if (event.key === "Escape") {
      if (event.defaultPrevented || event.isComposing || event.repeat || mode === "ide" ||
          sidePanel !== null || !showThread || settings.open || run.view.stopping ||
          document.querySelector("dialog[open], :popover-open:not([role=tooltip])")) return;
      if (threadTarget(event.target) && run.busy) { event.preventDefault(); run.stop(); }
      return;
    }
    if (mode === "ide" || event.defaultPrevented || document.querySelector("dialog[open]")) return;
    if (!isModifier(event)) return;
    const key = event.key.toLowerCase(), target = event.target;
    const editing = target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement || (target instanceof HTMLElement && target.isContentEditable);
    if (key === "b") { event.preventDefault(); toggleSidebar(); }
    else if (key === "n") { event.preventDefault(); setMode("agent"); newTask(); }
    else if (key === "z" && !editing && !event.altKey && !event.isComposing && !event.repeat &&
        run.sessionId() && !run.openingTask && taskVisible() && threadTarget(target)) {
      event.preventDefault();
      const focused = () => taskVisible() && document.activeElement === target;
      void run.checkpoints[event.shiftKey ? "redo" : "undo"](focused);
    }
  }

  $effect(() => {
    workspace.reconcile(
      new Set(run.view.subagents.items.map((item) => item.id)),
      new Set(topModuleSurfaces.map((item) => `${item.module}:${item.id}`)),
    );
  });

  onMount(() => {
    viewportWidth = window.innerWidth;
    workspace.restore(
      readPreference(WORKSPACE_LAYOUT_KEY, "liquid.workspace-layout"),
      readPreference(WORKSPACE_DOCK_KEY, ""),
    );
    const disconnect = run.connect();
    const openChild = (event: Event): void => {
      const id = (event as CustomEvent<{ id?: unknown }>).detail?.id;
      if (typeof id === "string" && run.view.subagents.items.some((item) => item.id === id)) {
        workspace.select(`subagent:${id}`, splitMode);
      }
    };
    const onLayoutEvent = (event: Event): void => {
      const next = (event as CustomEvent<WorkspaceLayout>).detail;
      if (next === "focus" || next === "split") workspace.setLayout(next, canSplit);
    };
    window.addEventListener(OPEN_SUBAGENT, openChild);
    window.addEventListener(WORKSPACE_LAYOUT_EVENT, onLayoutEvent);
    const refreshIde = (): void => { if (mode === "ide") void run.ide.requestRefresh(); };
    window.addEventListener("focus", refreshIde);
    return () => {
      disconnect();
      window.removeEventListener(OPEN_SUBAGENT, openChild);
      window.removeEventListener(WORKSPACE_LAYOUT_EVENT, onLayoutEvent);
      window.removeEventListener("focus", refreshIde);
    };
  });

  onDestroy(() => { toast.dispose(); });

  $effect(() => {
    document.title = windowTitle(startScreen ? "" : run.title);
    trackAppScreen({ mode, twinOpen, kanbanOpen, reviewOpen, surface: workspace.surface, layout: workspace.layout, viewportWidth, settingsOpen: settings.open });
  });
</script>

{#snippet taskHeader()}
  <MainHeader title={run.title || run.project} branch={run.branch} phase={run.view.phase}
    busy={run.view.busy} stopping={run.view.stopping} coolingDown={run.controls.coolingDown} onStop={run.stop}
    surface={workspace.surface} changes={run.view.thread.changeFiles.length} checkpoints={run.checkpoints.list.length}
    {splitMode} {canSplit} {dockOpen}
    subagents={run.view.subagents.items} moduleSurfaces={topModuleSurfaces}
    onSelect={selectSurface} onToggleDockOpen={() => workspace.toggleDockOpen()} onToggleSplit={() => workspace.toggleSplit(canSplit)} />
{/snippet}

<svelte:window onkeydown={onKeydown} bind:innerWidth={viewportWidth} />
<GooFilters />

<div class="app" data-harness-region="shell">
  <TitleBar
    sidebarHidden={mode === "ide" ? ideExplorerHidden : sidebarHidden}
    {mode} onModeChange={setMode}
    onToggleSidebar={toggleSidebar}
    onOpenSettings={() => settings.openPanel()}
  />
  <div class="body" class:sidebar-hidden={sidebarHidden || mode === "ide"}>
    <div class="project-sidebar" data-harness-region="sidebar">
      <ProjectNavigation
        {run} hidden={sidebarHidden || mode === "ide"}
        onSelectTask={selectTask} onNewTask={newTask}
        twinActive={twinOpen}
        onOpenTwin={() => { setMode("agent"); run.twin.dismissTransientErrors(); sidePanel = "twin"; }}
        kanbanActive={kanbanOpen}
        onOpenKanban={() => { setMode("agent"); sidePanel = "kanban"; }}
        reviewActive={reviewOpen}
        onOpenReview={() => { setMode("agent"); sidePanel = "review"; }}
        onOpenSettings={() => settings.openPanel()}
      />
    </div>
    <main class="workspace" data-harness-region="workspace" aria-label={t("Workspace")}>
      <div class="task-loading" role="status" class:sr-only={!run.openingTask}>{run.openingTask ? t("Opening task…") : ""}</div>
      <div class="workspace-content" aria-busy={run.openingTask !== null} hidden={mode === "ide"} inert={run.openingTask !== null || mode === "ide"}>
        <WorkspacePanels panel={sidePanel} {run} {kanban} {review} onClose={() => (sidePanel = null)} />
        <div class="task-workspace" hidden={sidePanel !== null} inert={sidePanel !== null}>
          {#if !startScreen && !splitMode}
            {@render taskHeader()}
          {/if}
          {#if selectedSubagent}
            <SubagentPane agent={selectedSubagent} action={run.view.subagents.action(selectedSubagent)} onStop={() => void run.task.stopSubagent(selectedSubagent.id)} />
          {:else if selectedModule}
            <ModuleApprovals items={run.view.thread.items} />
            {#key `${run.activeTask}:${selectedModule.module}:${selectedModule.id}:${selectedModule.revision}`}
              <ModuleSurface surface={selectedModule} sessionId={run.activeTask} {harness} />
            {/key}
          {:else}
            <div class="work-area" class:is-split={dockOpen && !dockMaximized} class:panel-only={!showThread}>
              <div class="thread-surface" hidden={!showThread} inert={!showThread} use:revealWhenShown={showThread}>
                {#if splitMode}
                  {@render taskHeader()}
                {/if}
                {#if mode === "agent"}
                  <MainPane
                    taskId={run.activeTask}
                    project={run.project}
                    cwd={run.info?.cwd ?? ""}
                    stopping={run.view.stopping}
                    canContinue={run.controls.canContinue}
                    controlCooldown={run.controls.coolingDown}
                    onContinue={() => run.controls.continue()}
                    items={run.history.items}
                    historyDisabled={run.history.blocked}
                    live={conversationLive.live}
                    liveLabel={conversationLive.liveLabel}
                    retryUntil={conversationLive.retryUntil}
                    pendingCalls={conversationLive.pendingCalls}
                    busy={run.busy}
                    isTalker={run.view.isTalker}
                    {focusToken}
                    {composer}
                    onOpenChanges={openChanges}
                    onNavigateSummary={navigateSummary}
                    onSummaryInteraction={run.task.summaryInteraction}
                    onRepeat={(prompt) => run.repeat(prompt)}
                    onEditMessage={(id, text) => run.history.begin(id, text)}
                    editing={run.history.editing}
                    onCancelEdit={() => run.history.cancel()}
                    onSaveEdit={(...args) => run.history.save(...args)}
                    onSelectVersion={(id, variant) => run.history.select(id, variant)}
                    onModelSelect={(provider, model) => run.setModel(provider, model)}
                    onReasoningChange={(value) => run.setReasoning(value)}
                    onDifficultyChange={run.setDifficulty}
                    onVariantChange={(value) => run.setVariant(value)}
                    queued={run.view.queued}
                    sendMode={run.sendMode}
                    contexts={run.contextMentions}
                    files={run.files}
                    {tasks}
                    {recentProjects}
                    onRequestFiles={() => void run.loadFiles()}
                    onCommand={handleCommand}
                    onPickAttachments={pickAttachments}
                    onPasteImage={pasteImage}
                    onCompact={(focus) => void run.task.compact(focus)}
                    onSend={(...args) => run.submit(...args)}
                    onSelectTask={selectTask}
                    onSelectProject={(path) => void switchProject(path)}
                    onChooseFolder={() => void switchProject("pick")}
                    onChooseProjectless={() => void switchProject(null)}
                    onQueueSend={(id) => run.task.sendQueued(id)}
                    onQueueEdit={(id, text) => run.task.editQueued(id, text)}
                    onQueueRemove={(id) => run.task.removeQueued(id)}
                    onSendModeChange={(mode) => run.setSendMode(mode)}
                    onStop={() => run.stop()}
                    jobs={run.view.jobs}
                    progress={run.view.progress}
                    budget={run.view.taskBudget ?? run.view.budget}
                    questions={run.view.questions.items}
                    twin={run.view.twin}
                    twinEnabled={run.twin.enabled}
                    onOpenTwin={() => { setMode("agent"); run.twin.dismissTransientErrors(); sidePanel = "twin"; }}
                    onOpenModels={() => void settings.openPanel("models")}
                  />
                {/if}
              </div>
              {#snippet chats()}
                {#key run.view.subagents.messenger}
                  <AgentChats agents={run.view.subagents.items} messenger={run.view.subagents.messenger} onPost={run.task.postMessage} docked={splitMode} />
                {/key}
              {/snippet}
              <InspectorPanel {chats} hidden={!showPanel} activeTab={activeInspectorTab} split={splitMode} maximized={dockMaximized}
                openTabs={workspace.dockTabs} mountedTabs={workspace.mountedDockTabs} surfaces={dockSurfaces} sessionId={run.activeTask}
                files={run.view.thread.changeFiles} {focusChangePath} terminal={run.view.thread.terminalLines} terminals={run.terminals}
                onOpenFile={(path, line) => void fileViewer.open(path, line)} checkpoints={run.checkpoints.list} checkpointStatus={run.checkpoints.status} shellCheckpoints={run.info?.shellCheckpoints}
                onRestoreCheckpoint={(id, target) => void run.checkpoints.restore(id, target)} onRefreshCheckpoints={() => void run.checkpoints.refresh()}
                subagents={run.view.subagents.items} subagentAction={(agent) => run.view.subagents.action(agent)}
                onStopSubagent={(id) => void run.task.stopSubagent(id)} moduleSurfaces={topModuleSurfaces} moduleHarness={harness}
                threadItems={run.view.thread.items} onSelectDockTab={(id) => workspace.activateDockTab(id)}
                onCloseDockTab={(id) => workspace.closeDockTab(id)} onMoveDockTab={(fromId, toId) => workspace.moveDockTab(fromId, toId)}
                onAddDockTab={(id) => { if (id === "terminal") terminalDockOpen = false; workspace.openInDock(id); }}
                onToggleMaximize={() => workspace.toggleDockMaximized()} onCollapseDock={() => workspace.toggleDockOpen()} />
            </div>
          {/if}
        </div>
        <TerminalDrawer store={run.terminals} open={showTerminalDrawer} commandLines={run.view.thread.terminalLines} onClose={() => (terminalDockOpen = false)} onOpenFile={(path, line) => void fileViewer.open(path, line)} />
      </div>
      {#if ideEntered && IdePane}
        <IdePane {run} active={mode === "ide"} explorerHidden={ideExplorerHidden}
          onShowExplorer={() => (ideExplorerHidden = false)} onToggleExplorer={() => (ideExplorerHidden = !ideExplorerHidden)} onChooseProject={() => void switchProject("pick")}
          onShowAgent={() => { workspace.select("thread"); setMode("agent"); }} onCommand={handleCommand} />
      {/if}
      {#if mode === "agent" && (sidePanel !== null || selectedSubagent || selectedModule || !showThread)}
        <Toast workspace />
      {/if}
    </main>
  </div>
</div>

{#if run.checkpoints.prompt}
  <RestoreDialog
    prompt={run.checkpoints.prompt}
    onResolve={(choice) => void run.checkpoints.resolve(choice)}
    onDismiss={() => run.checkpoints.dismiss()}
  />
{/if}
{#if FileViewer}<FileViewer />{/if}
{#if SettingsModal}<SettingsModal hookRuns={run.view.hookRuns} dictionary={run.dictionary} />{/if}
<ExtensionRequests />
<SkillCardsWindow {run} />
<ModuleInterfaceHost snapshot={run.modules.state} {harness} />
{#if !settings.open}<ServiceRecovery />{/if}
<TooltipLayer />
{#if run.migration.snapshot && StorageMigration}
  <StorageMigration state={run.migration.snapshot} onStart={run.migration.start} onAccept={run.migration.accept} />
{:else if showOnboarding && OnboardingModal}
  <OnboardingModal dismissible={settings.onboardingOpen} onClose={() => { settings.onboardingOpen = false; }} onComplete={() => { settings.onboardingOpen = false; onboardingDone = true; focusToken += 1; }} />
{/if}

<style>
  @property --project-sidebar-reveal { syntax: "<number>"; inherits: true; initial-value: 1; }
  .app { --titlebar-h: 50px; --shell-frame: var(--custom-shell-frame, #121212); display: grid; grid-template-rows: var(--titlebar-h) minmax(0, 1fr); height: 100dvh; background: var(--shell-frame); }
  .body { display: grid; grid-template-columns: calc(var(--sidebar-w) * var(--project-sidebar-reveal)) minmax(0, 1fr); min-height: 0; background: var(--shell-frame); }
  .body.sidebar-hidden { --project-sidebar-reveal: 0; }
  .project-sidebar { display: flex; grid-column: 1; grid-row: 1; width: var(--sidebar-w); min-height: 0; translate: calc((var(--project-sidebar-reveal) - 1) * 100%) 0; }
  .project-sidebar :global(.sidebar) { width: 100%; }
  .sidebar-hidden .project-sidebar { visibility: hidden; }
  @media (prefers-reduced-motion: no-preference) {
    .body { transition: --project-sidebar-reveal 220ms var(--ease-drawer); }
    .project-sidebar { transition: visibility 220ms; }
  }
  .workspace {
    grid-column: 2; grid-row: 1;
    position: relative;
    display: flex; flex-direction: column;
    min-width: 0; min-height: 0;
    margin: 0 8px 8px 0;
    border-radius: 12px;
    overflow: hidden;
    background: var(--bg);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.055), 0 0 0 1px var(--line);
  }
  .sidebar-hidden .workspace { margin-left: 8px; }
  .workspace-content { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; }
  .task-workspace { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; }
  .workspace-content[inert] { opacity: 0.45; }
  .task-loading:not(.sr-only) { position: absolute; z-index: 10; inset: 14px 16px auto auto; max-width: calc(100% - 32px); padding: 8px 11px; border: 1px solid var(--line-strong); border-radius: 8px; background: var(--raised); color: var(--text); font-size: 13px; overflow-wrap: anywhere; }
  .work-area { display: grid; flex: 1; grid-template-columns: minmax(0, 1fr) 0; min-height: 0; min-width: 0; }
  .work-area.is-split { grid-template-columns: minmax(0, 1fr) var(--panel-w); }
  .work-area.panel-only { grid-template-columns: 0 minmax(0, 1fr); }
  .thread-surface { grid-column: 1; grid-row: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .work-area :global(.panel) { grid-column: 2; grid-row: 1; }
  @media (max-width: 720px) {
    .body { grid-template-columns: 0 minmax(0, 1fr); }
    .project-sidebar { position: absolute; inset: var(--titlebar-h) auto 0 0; z-index: 20; width: min(300px, calc(100vw - 48px)); box-shadow: 12px 0 32px #0006; }
  }
</style>
