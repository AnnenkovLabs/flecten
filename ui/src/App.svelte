<script lang="ts">
  import { browser } from "./lib/remote/state.svelte"; import { watchNotices } from "./lib/remote/notices";
  import { watchExtensions } from "./lib/settings/extensions.svelte";
  import { phone, phoneViewport, swipeClose } from "./lib/phone.svelte";
  import PhoneHeader from "./components/remote/PhoneHeader.svelte";
  import Connection from "./components/remote/Connection.svelte";
  import { t } from "./lib/i18n.svelte";
  import { onDestroy, onMount, setContext } from "svelte";
  import Icon from "./components/Icon.svelte";
  import GooFilters from "./components/GooFilters.svelte";
  import ServiceRecovery from "./components/ServiceRecovery.svelte";
  import TooltipLayer from "./components/controls/TooltipLayer.svelte";
  import MainHeader from "./components/MainHeader.svelte";
  import AgentChats from "./components/AgentChats.svelte";
  import InspectorPanel from "./components/InspectorPanel.svelte";
  import MainPane from "./components/MainPane.svelte";
  import RestoreDialog from "./components/RestoreDialog.svelte";
  import ProjectNavigation from "./components/ProjectNavigation.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import Toast from "./components/Toast.svelte";
  import ElicitationWindow from "./components/mcp/ElicitationWindow.svelte";
  import SkillCardsWindow from "./components/skills/SkillCardsWindow.svelte";
  import SubagentPane from "./components/SubagentPane.svelte";
  import ModuleSurface from "./components/ModuleSurface.svelte";
  import ModuleApprovals from "./components/ModuleApprovals.svelte";
  import ModuleInterfaceHost from "./components/ModuleInterfaceHost.svelte";
  import TerminalDrawer from "./components/terminal/TerminalDrawer.svelte";
  import WorkspacePanels from "./components/WorkspacePanels.svelte";
  import { themeState } from "./lib/theme.svelte"; import { AtlasStore, atlasKey } from "./lib/atlas/store.svelte";
  import Flamewake from "./components/flamewake/Flamewake.svelte";
  import { flamewake } from "./lib/flamewake/store.svelte";
  import { LinesStore, linesKey } from "./lib/lines/store.svelte"; import { watchActivity } from "./lib/lines/activity.svelte";
  import Inbox from "./components/lines/Inbox.svelte"; import SendToLine from "./components/lines/SendToLine.svelte";
  import LinesSpace from "./components/lines/LinesSpace.svelte";
  import LineSettings from "./components/lines/LineSettings.svelte"; import Activity from "./components/lines/Activity.svelte"; import Work from "./components/lines/Work.svelte";
  import Atlas from "./components/atlas/Atlas.svelte";
  import { createReviewRuntime } from "./lib/review/host";
  import { provideChats } from "./lib/chats";
  import { lazyComponent } from "./lib/lazy-component.svelte";
  import { createGitRuntime, submitIsolated } from "./lib/git/host.svelte";
  import { moduleHarness } from "./lib/modules/harness";
  import { OPEN_SUBAGENT } from "./lib/run/intents";
  import { getDesktop, pasteImage, pickAttachments } from "./lib/desktop";
  import { switchProject as switchProjectTo } from "./lib/switch-project";
  import { exportThreadMarkdown } from "./lib/export-thread";
  import { connectAgentWindow } from "./lib/agent-ui/connect";
  import type { AppShell } from "./lib/agent-ui/window";
  import { windowTitle } from "./lib/format";
  import { recentSessionProjects, recentTasks } from "./lib/new-session";
  import { isModifier } from "./lib/platform";
  import { RunStore } from "./lib/run.svelte"; import { showAgentBrowser } from "./lib/browser/reveal.svelte";
  import { settings } from "./lib/settings.svelte";
  import { toast } from "./lib/toast.svelte";
  import { canSplitWorkspace, Workspace, WORKSPACE_LAYOUT_KEY } from "./lib/workspace.svelte";
  import { tabMemory, WORKSPACE_DOCK_KEY } from "./lib/dock/tab-memory.svelte";
  import { buildDockSurfaces } from "./lib/workspace-surfaces";
  import { connectDock } from "./lib/dock/connect.svelte";
  import type { TabId } from "./lib/types";
  import { MODEL_PICKER_EVENT, requestThreadSearch } from "./lib/ui-polish";
  import { fileViewer } from "./lib/file-viewer.svelte";
  import type { SummaryDestination } from "./lib/markdown/summary-navigation";
  import { twinPowerContext } from "./lib/twin/context";
  import { readPreference } from "./lib/preference-storage";
  import { revealWhenShown } from "./lib/motion";
  import { conversationLiveState } from "./lib/run/worker-mirrors";
  import { trackAppScreen, trackSlashCommand } from "./lib/telemetry";
  import { hasBlockingOverlay, runTerminalShortcut, terminalShortcut, type TerminalShortcutAction } from "./lib/terminal/shortcut";
  import { isTerminalFocused } from "./lib/terminal/xterm-config";
  const run = new RunStore();
  setContext(twinPowerContext, () => run.twin.power);
  const harness = moduleHarness(run);
  const conversationLive = $derived(conversationLiveState(run.view));
  const composer = $derived({
    context: run.contextView, commands: run.commands,
    providers: run.info?.providers ?? [],
    provider: run.provider, model: run.model,
    reasoning: run.reasoning,
    difficulty: run.difficulty, variant: run.variant,
  });
  const startScreen = $derived(run.view.thread.items.length === 0 && !run.view.live);
  const tasks = $derived(recentTasks(run));
  const recentProjects = $derived(recentSessionProjects(run.projects, run.project && run.info?.cwd ? run.front.key : null));
  const switchProject = (target: Parameters<typeof switchProjectTo>[1]) => switchProjectTo(run, target);
  let sidebarHidden = $state(false);
  let drawer = $state(false);
  const closeDrawer = () => drawer = false;
  let sidePanel = $state<"twin" | "review" | null>(null);
  const twinOpen = $derived(sidePanel === "twin");
  const reviewOpen = $derived(sidePanel === "review");
  let terminalDockOpen = $state(false);
  let previousMode = $state<"agent" | "ide" | "atlas">("agent");
  const mode = $derived(flamewake.open ? "agent" : previousMode);
  $effect(() => { void flamewake.open; closeDrawer(); });
  let ideExplorerHidden = $state(false); let ideEntered = $state(false);
  function setMode(next: "agent" | "ide" | "atlas"): void {
    if (mode === "atlas" && next !== mode && atlas.doc?.dirty) { void atlas.doc.flush().then(ok => { if (ok) setMode(next); }); return; }
    sidePanel = null;
    flamewake.open = false;
    previousMode = next;
    if (next === "ide") ideEntered = true;
  }
  const showChat = (id?: string): void => { if (id) selectTask(id); else { sidePanel = null; workspace.select("thread"); } };
  const atlas = new AtlasStore(run, id => { setMode("agent"); showChat(id); }); setContext(atlasKey, atlas);
  /** Flexure has one sidebar for every place, folded where the list of that place would be. */
  const oneSidebar = $derived(themeState.current === "flexure" && !phone.current);
  const hidden = $derived(oneSidebar && mode === "atlas" ? atlas.collapsed : oneSidebar && mode === "ide" ? ideExplorerHidden : mode === "atlas" || (phone.current ? !drawer : sidebarHidden || mode === "ide"));
  const lines = new LinesStore(run, async () => {
    if (mode === "atlas" && atlas.doc?.dirty && !await atlas.doc.flush()) return false;
    closeDrawer(); setMode("agent"); workspace.select("thread"); return true;
  }, async path => {
    await atlas.refresh("personal");
    const entry = atlas.trees.personal?.entries.find(page => page.path === path);
    if (entry) { await atlas.open(entry,"personal"); setMode("atlas"); }
  });
  setContext(linesKey, lines); $effect(() => lines.reconcile());
  const inLines = $derived(mode === "agent" && lines.inside);
  const leaving = (go: () => void) => { if (inLines) void lines.code().then(go); else go(); };
  watchActivity(lines, run, () => settings.open ? "Settings" : flamewake.open ? "Flamewake" : mode !== "agent" ? mode : inLines ? `Lines ${lines.current?.line.name ?? ""}`.trim() : sidePanel ?? (startScreen ? "new chat" : "chat"));
  const review = createReviewRuntime(run, showChat);
  const workspace = new Workspace();
  const git = createGitRuntime(run, showChat, () => openPanel("pull"));
  provideChats(run, showChat);
  const topModuleSurfaces = $derived(run.modules.state.surfaces.filter((s) => !s.placement));
  const agentBrowser = showAgentBrowser(run, workspace, () => splitMode && !phone.current && mode === "agent" && sidePanel === null, () => phone.current);
  const dockSurfaces = $derived(
    buildDockSurfaces({
      changes: run.view.thread.changeFiles.length,
      checkpoints: run.checkpoints.list.length,
      subagents: run.view.subagents.items, sideSubagents: run.side.subagents.filter(({ id }) => workspace.surface === `subagent:${id}` || workspace.dockTabs.includes(`subagent:${id}`)),
      moduleSurfaces: topModuleSurfaces, browser: agentBrowser.status, pull: { number: git.pullNumber, open: workspace.surface === "pull" || workspace.dockTabs.includes("pull") },
    }),
  );
  let viewportWidth = $state(1480);
  const sidebarWidth = $derived(sidebarHidden ? 0 : viewportWidth <= 1220 ? 250 : Math.max(270, Math.min(300, viewportWidth * 0.18)));
  const canSplit = $derived(canSplitWorkspace(viewportWidth, sidebarWidth + 56));
  const splitMode = $derived(canSplit && workspace.splits && !startScreen);
  const dockOpen = $derived(splitMode && workspace.dockOpen);
  const dockMaximized = $derived(dockOpen && workspace.dockMaximized && workspace.activeDockTab !== null);
  const allSubagents = $derived([...run.view.subagents.items, ...run.side.subagents]);
  const selectedSubagent = $derived(!splitMode ? allSubagents.find((item) => workspace.surface === `subagent:${item.id}`) : undefined);
  const selectedModule = $derived(!splitMode ? topModuleSurfaces.find((item) => workspace.surface === `module:${item.module}:${item.id}`) : undefined);
  const showPanel = $derived(splitMode ? dockOpen : (!selectedSubagent && !selectedModule && !startScreen && workspace.surface !== "thread"));
  const showThread = $derived(startScreen || (splitMode ? !dockMaximized : workspace.surface === "thread"));
  const activeInspectorTab = $derived(splitMode ? workspace.activeDockTab : workspace.surface === "thread" ? workspace.panel : workspace.surface);
  const agentTerminalVisible = $derived(sidePanel === null && !startScreen && (splitMode ? dockOpen && workspace.activeDockTab === "terminal" : !selectedSubagent && !selectedModule && workspace.surface === "terminal"));
  const showTerminalDrawer = $derived(mode === "agent" && !reviewOpen && terminalDockOpen && !agentTerminalVisible);
  let focusToken = $state(0);
  const dockKeydown = connectDock(run, workspace, atlas, {
    split: () => splitMode && mode === "agent" && sidePanel === null && !flamewake.open && !inLines,
    canSplit: () => canSplit, phone: () => phone.current, panels: () => dockSurfaces, hasBrowser: () => agentBrowser.present,
    reveal: async () => { setMode("agent"); if (inLines) await lines.code(); },
  }, () => mode === "agent" && !flamewake.open && !inLines && !phone.current && sidePanel === null && !startScreen);
  let onboardingDone = $state(false); $effect(() => (browser ? watchNotices(run.activeTask) : undefined));
  const showOnboarding = $derived(settings.onboardingOpen || (!browser && Boolean(run.info?.onboardingRequired) && !run.migration.snapshot && !onboardingDone));
  const idePaneView = lazyComponent(() => ideEntered, () => import("./components/ide/IdePane.svelte"));
  const settingsModalView = lazyComponent(() => settings.open, () => import("./components/SettingsModal.svelte"));
  const fileViewerView = lazyComponent(() => fileViewer.current, () => import("./components/FileViewer.svelte"));
  const storageMigrationView = lazyComponent(() => run.migration.snapshot, () => import("./components/StorageMigration.svelte"));
  const onboardingModalView = lazyComponent(() => showOnboarding, () => import("./components/onboarding/OnboardingModal.svelte"));
  $effect(() => {
    if (!phone.current) { closeDrawer(); return; }
    if (mode === "ide") setMode("agent");
    if (twinOpen) sidePanel = null;
    if (workspace.surface === "terminal" || workspace.surface === "browser") workspace.select("thread");
    terminalDockOpen = false;
  });
  function toggleSidebar(): void {
    if (mode === "atlas") { atlas.toggleNav(); return; }
    if (phone.current) { drawer = !drawer; return; }
    if (mode === "ide") ideExplorerHidden = !ideExplorerHidden;
    else sidebarHidden = !sidebarHidden;
  }
  function selectSurface(surface: Parameters<Workspace["select"]>[0]): void {
    if (phone.current && (surface === "terminal" || surface === "browser")) return;
    if (surface === "terminal") terminalDockOpen = false;
    workspace.select(surface, splitMode);
  }
  let focusChangePath = $state<string | undefined>(undefined);
  const openPanel = (tab: TabId): void => selectSurface(tab);
  const openChanges = (path?: string): void => { focusChangePath = path; openPanel("changes"); };
  const handleTerminalShortcut = (action: TerminalShortcutAction): void => runTerminalShortcut(action, {
    split: splitMode, visible: agentTerminalVisible, drawerOpen: terminalDockOpen, workspace,
    setDrawer: (open) => (terminalDockOpen = open), create: () => void run.terminals.create(),
  });
  function navigateSummary(destination: SummaryDestination): void {
    switch (destination.kind) {
      case "settings": void settings.openPanel(destination.section); break;
      case "panel": selectSurface(destination.panel); break;
      case "file": void fileViewer.open(destination.path, destination.line); break;
      case "models": window.dispatchEvent(new CustomEvent(MODEL_PICKER_EVENT, { detail: { query: "" } })); break;
    }
  }
  function newTask(): void {
    closeDrawer();
    flamewake.open = false;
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
      case "terminal": if (phone.current) break; if (startScreen) terminalDockOpen = true; else openPanel("terminal"); break;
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
    closeDrawer();
    flamewake.open = false;
    sidePanel = null;
    workspace.select("thread");
    void run.selectTask(id);
  }
  function onKeydown(event: KeyboardEvent): void {
    if (run.migration.snapshot || showOnboarding) return;
    if (flamewake.open && !drawer && event.key === "Escape") {
      if (!event.isComposing && !event.repeat && !event.defaultPrevented && !document.querySelector("dialog[open], :popover-open:not([role=tooltip])")) flamewake.escape();
      return;
    }
    if (!flamewake.open && mode !== "ide" && !isTerminalFocused(event.target)) lines.shortcut(event);
    if (mode === "atlas" || event.defaultPrevented) return;
    if (drawer && event.key === "Escape") { closeDrawer(); return; }
    const termAction = !flamewake.open && !inLines && !phone.current && mode === "agent" && !reviewOpen && !event.defaultPrevented ? terminalShortcut(event) : null;
    if (termAction) {
      if (hasBlockingOverlay(document, settings.open, Boolean(run.migration.snapshot))) return;
      event.preventDefault();
      if (!event.repeat) handleTerminalShortcut(termAction);
      return;
    }
    if (isTerminalFocused(event.target)) return;
    if ((flamewake.open || inLines) && event.key.toLowerCase() !== "b") return;
    if (dockKeydown(event)) return;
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
  const agentShell: AppShell = {
    view: () => (flamewake.open ? "flamewake" : inLines ? "lines" : mode),
    show: async (next) => {
      if (mode === "atlas" && next !== "atlas" && atlas.doc?.dirty && !(await atlas.doc.flush())) return false;
      if (inLines) await lines.code();
      setMode(next);
      return true;
    },
    sidePanel: () => sidePanel, setSidePanel: (panel) => (sidePanel = panel),
    sidebarOpen: () => !(mode === "atlas" ? atlas.collapsed : hidden), toggleSidebar,
    split: () => splitMode, canSplit: () => canSplit, startScreen: () => startScreen,
    terminalDrawer: () => showTerminalDrawer, setTerminalDrawer: (open) => (terminalDockOpen = open),
    selectSurface, openPull: (number) => git.openPull(number), phone: () => phone.current,
    blocked: () => (run.migration.snapshot || showOnboarding ? "Flecten is being set up on screen." : null),
  };
  onMount(watchExtensions);
  onMount(() => {
    const detachAgent = connectAgentWindow({ run, workspace, atlas, shell: agentShell, settings, files: fileViewer, desktop: getDesktop, focused: () => document.hasFocus() });
    viewportWidth = window.innerWidth;
    workspace.restore(
      readPreference(WORKSPACE_LAYOUT_KEY, "liquid.workspace-layout"),
      tabMemory.read(WORKSPACE_DOCK_KEY),
    );
    const detachLines = lines.connect(); const detachAtlas = atlas.connect();
    const detachFlamewake = flamewake.connect();
    const disconnect = run.connect();
    const openChild = (event: Event): void => {
      const id = (event as CustomEvent<{ id?: unknown }>).detail?.id;
      if (typeof id === "string" && run.side.ownerOf(id)) {
        workspace.select(`subagent:${id}`, splitMode);
      }
    };
    window.addEventListener(OPEN_SUBAGENT, openChild);
    const refreshIde = (): void => { if (mode === "ide" || run.ide.tabs.length) void run.ide.requestRefresh(); };
    window.addEventListener("focus", refreshIde);
    return () => {
      detachAgent(); detachLines(); detachAtlas(); detachFlamewake(); disconnect();
      window.removeEventListener(OPEN_SUBAGENT, openChild);
      window.removeEventListener("focus", refreshIde);
    };
  });
  onDestroy(() => { toast.dispose(); });
  $effect(() => {
    document.title = windowTitle(startScreen ? "" : run.title);
    if (mode !== "atlas") trackAppScreen({ mode, twinOpen, reviewOpen, surface: workspace.surface, layout: workspace.layout, viewportWidth, settingsOpen: settings.open });
  });
</script>
{#snippet taskHeader()}
  <MainHeader title={run.title || run.project} phase={run.view.phase}
    busy={run.view.busy} stopping={run.view.stopping} coolingDown={run.controls.coolingDown} onStop={run.stop}
    surface={workspace.surface} changes={run.view.thread.changeFiles} {splitMode} {canSplit} {dockOpen} computer={run.front.computer}
    onSelect={selectSurface} onToggleDockOpen={() => workspace.toggleDockOpen()} onToggleSplit={() => workspace.toggleSplit(canSplit)} />
{/snippet}
<svelte:window onkeydown={onKeydown} bind:innerWidth={viewportWidth} />
<GooFilters />
<div class="app" class:bare={phone.current && (flamewake.open || inLines && !lines.inbox && !!lines.current)} data-harness-region="shell" use:phoneViewport>
  {#if phone.current && mode === "atlas"}
    <header class="atlas-head"><button aria-label={t("Show sidebar")} onclick={toggleSidebar}><Icon name="menu" /></button><Icon name="book" />{t("Atlas")}<button onclick={() => setMode("agent")}>{t("Agent")}</button></header>
  {:else if phone.current && (inLines || flamewake.open)}
    {#if !flamewake.open && (!lines.current || lines.inbox)}
      <header class="atlas-head" style:color="var(--lines)"><button aria-label={t("Show projects panel")} onclick={toggleSidebar}><Icon name="menu" /></button><Icon name="lines" size={20} />{t("Lines")}</header>
    {/if}
  {:else if phone.current}
    <PhoneHeader {run} sheet={!!sidePanel || !showThread}
      title={reviewOpen ? t("Code review") : selectedSubagent?.name ?? (showThread ? run.title : workspace.surface === "history" ? t("History") : t("Changes"))}
      onMenu={toggleSidebar} onBack={() => { sidePanel = null; workspace.select("thread"); }} onChanges={() => openChanges()} />
  {:else}
    <TitleBar inLines={inLines || flamewake.open} sidebarHidden={mode === "atlas" ? atlas.collapsed : hidden} {mode} onModeChange={(next) => leaving(() => setMode(next))} onToggleSidebar={toggleSidebar} onOpenSettings={() => settings.openPanel()} />
  {/if}
  <div class="body" class:sidebar-hidden={hidden}>
    {#if drawer}<button class="drawer-backdrop" aria-label={t("Collapse projects panel")} onclick={closeDrawer}></button>{/if}
    <div class="project-sidebar" data-harness-region="sidebar" use:swipeClose={closeDrawer}>
      <ProjectNavigation {run} {hidden} {mode} onModeChange={(next) => leaving(() => setMode(next))} onToggle={toggleSidebar} onNavigate={() => { flamewake.open = false; closeDrawer(); }}
        onSelectTask={selectTask} onNewTask={newTask}
        twinActive={twinOpen}
        linesActive={inLines}
        onOpenTwin={() => leaving(() => { setMode("agent"); run.twin.dismissTransientErrors(); sidePanel = "twin"; })}
        kanbanActive={mode === "atlas" && atlas.view === "board"} onOpenKanban={() => leaving(() => { closeDrawer(); setMode("atlas"); void atlas.openBoards(); })}
        reviewActive={reviewOpen}
        onOpenReview={() => leaving(() => { closeDrawer(); setMode("agent"); sidePanel = "review"; })}
        onOpenSettings={() => { closeDrawer(); void settings.openPanel(); }}
      />
    </div>
    <main inert={drawer} class="workspace" data-harness-region="workspace" aria-label={t("Workspace")}>
      <Connection detail />
      <div class="task-loading" role="status" class:sr-only={!run.openingTask}>{run.openingTask ? t("Opening task…") : ""}</div>
      {#if flamewake.open}
        <Flamewake onMenu={toggleSidebar} openNotes={() => lines.editPage("flamewake/notes.md")} />
      {:else if inLines}
        {#if lines.inbox}<Inbox/>{:else if lines.current}{#key lines.current.sessionId}<LinesSpace item={lines.current} onCommand={handleCommand} onMenu={phone.current ? toggleSidebar : undefined} />{/key}
        {:else}<Toast workspace />{/if}
      {:else}
      <div class="workspace-content" aria-busy={run.openingTask !== null} hidden={mode !== "agent"} inert={run.openingTask !== null || mode !== "agent"}>
        <WorkspacePanels panel={sidePanel} {run} {review} onClose={() => (sidePanel = null)} />
        <div class="task-workspace" hidden={sidePanel !== null} inert={sidePanel !== null}>
          {#if !phone.current && !startScreen && !splitMode}
            {@render taskHeader()}
          {/if}
          {#if selectedSubagent}
            <SubagentPane agent={selectedSubagent} action={run.view.subagents.action(selectedSubagent)} onStop={() => void run.side.ownerOf(selectedSubagent.id)?.task.stopSubagent(selectedSubagent.id)} />
          {:else if selectedModule}
            <ModuleApprovals items={run.view.thread.items} />
            {#key `${run.activeTask}:${selectedModule.module}:${selectedModule.id}:${selectedModule.revision}`}
              <ModuleSurface surface={selectedModule} sessionId={run.activeTask} {harness} />
            {/key}
          {/if}
          {#if phone.current || (!selectedSubagent && !selectedModule)}
            <div hidden={!!selectedSubagent || !!selectedModule} class="work-area" class:is-split={dockOpen && !dockMaximized} class:panel-only={!showThread}>
              <div class="thread-surface" hidden={!showThread} inert={!showThread} use:revealWhenShown={showThread}>
                {#if splitMode}
                  {@render taskHeader()}
                {/if}
                {#if mode === "agent"}
                  <MainPane
                    taskId={run.activeTask} project={run.project} cwd={run.info?.cwd ?? ""} location={run.front.location} stopping={run.view.stopping} canContinue={run.controls.canContinue}
                    controlCooldown={run.controls.coolingDown} onContinue={() => run.controls.continue()}
                    items={lines.withSent(run.history.items)} historyDisabled={run.history.blocked} live={conversationLive.live} liveLabel={conversationLive.liveLabel}
                    retryUntil={conversationLive.retryUntil} pendingCalls={conversationLive.pendingCalls}
                    busy={run.busy} isTalker={run.view.isTalker} {focusToken} {composer}
                    onOpenChanges={openChanges} onNavigateSummary={navigateSummary}
                    onSummaryInteraction={run.task.summaryInteraction} onRepeat={(prompt) => run.repeat(prompt)}
                    onEditMessage={(id, text) => run.history.begin(id, text)} editing={run.history.editing}
                    onCancelEdit={() => run.history.cancel()} onSaveEdit={(...args) => run.history.save(...args)}
                    onSelectVersion={(id, variant) => run.history.select(id, variant)} onModelSelect={(provider, model) => run.setModel(provider, model)}
                    onReasoningChange={(value) => run.setReasoning(value)} onDifficultyChange={run.setDifficulty}
                    onVariantChange={(value) => run.setVariant(value)} queued={run.view.queued} sendMode={run.sendMode}
                    contexts={run.contextMentions} files={run.files} {tasks} {recentProjects}
                    onRequestFiles={() => void run.loadFiles()} onCommand={handleCommand}
                    onPickAttachments={pickAttachments} onPasteImage={pasteImage}
                    onCompact={(focus) => void run.task.compact(focus)} onSend={(...args) => git.isolated && startScreen ? submitIsolated(git, run, args) : run.submit(...args)}
                    onSelectTask={selectTask} onSelectProject={switchProject}
                    onChooseFolder={() => void switchProject("pick")} onChooseProjectless={() => void switchProject(null)}
                    onQueueSend={(id) => run.task.sendQueued(id)} onQueueEdit={(id, text) => run.task.editQueued(id, text)}
                    onQueueRemove={(id) => run.task.removeQueued(id)} onSendModeChange={(mode) => run.setSendMode(mode)}
                    onStop={() => run.stop()} jobs={run.view.jobs} progress={run.view.progress}
                    budget={run.view.taskBudget ?? run.view.budget} questions={run.view.questions.items} planning={run.view.state?.planning ? run.view.state.sessionId : undefined}
                    twin={run.view.twin} twinEnabled={run.twin.enabled} onOpenTwin={() => { setMode("agent"); run.twin.dismissTransientErrors(); sidePanel = "twin"; }}
                    onOpenModels={() => void settings.openPanel("models")}
                  />
                {/if}
              </div>
              {#snippet chats()}
                {#key run.view.subagents.messenger}
                  <AgentChats agents={run.view.subagents.items} messenger={run.view.subagents.messenger} onPost={run.task.postMessage} docked={splitMode} />
                {/key}
              {/snippet}
              <InspectorPanel {chats} hidden={!showPanel} activeTab={activeInspectorTab} split={splitMode} maximized={dockMaximized} onScreen={mode === "agent" && sidePanel === null} openTabs={workspace.dockTabs} mountedTabs={workspace.mountedDockTabs} sessionId={run.activeTask}
              files={run.view.thread.changeFiles} {focusChangePath} terminal={run.view.thread.terminalLines} terminals={run.terminals} browser={run.browser} onOpenFile={(path, line) => void fileViewer.open(path, line)} checkpoints={run.checkpoints.list} checkpointStatus={run.checkpoints.status} shellCheckpoints={run.info?.shellCheckpoints} otherChatOf={run.otherChatOf}
              onRestoreCheckpoint={(id, target) => void run.checkpoints.restore(id, target)} onRefreshCheckpoints={() => void run.checkpoints.refresh()} subagents={allSubagents} subagentAction={(agent) => run.view.subagents.action(agent)}
              onStopSubagent={(id) => void run.side.ownerOf(id)?.task.stopSubagent(id)} moduleSurfaces={topModuleSurfaces} moduleHarness={harness} threadItems={run.view.thread.items} />
            </div>
          {/if}
        </div>
        <TerminalDrawer store={run.terminals} open={showTerminalDrawer} commandLines={run.view.thread.terminalLines} onClose={() => (terminalDockOpen = false)} onOpenFile={(path, line) => void fileViewer.open(path, line)} />
      </div>
      {/if}
      {#if mode === "atlas"}<Atlas {atlas} /><Toast workspace />{/if}
      {#if ideEntered && idePaneView.current}
        <idePaneView.current {run} active={mode === "ide"} explorerHidden={ideExplorerHidden}
          onShowExplorer={() => (ideExplorerHidden = false)} onToggleExplorer={() => (ideExplorerHidden = !ideExplorerHidden)} onChooseProject={() => void switchProject("pick")}
          onShowAgent={() => { workspace.select("thread"); setMode("agent"); }} onCommand={handleCommand} />
      {/if}
      {#if !flamewake.open && mode === "agent" && (sidePanel !== null || selectedSubagent || selectedModule || !showThread)}
        <Toast workspace />
      {/if}
    </main>
  </div>
</div>
{#if lines.sheet}<LineSettings />{/if}{#if lines.panel}{@const target = lines.find(lines.target)}{#if target}{#if lines.panel === "work"}<Work item={target} />{:else}<Activity item={target} />{/if}{/if}{/if}{#if lines.share}<SendToLine share={lines.share}/>{/if}
{#if run.checkpoints.prompt}
  <RestoreDialog
    prompt={run.checkpoints.prompt}
    onResolve={(choice) => void run.checkpoints.resolve(choice)}
    onDismiss={() => run.checkpoints.dismiss()}
  />
{/if}
{#if fileViewerView.current}<fileViewerView.current />{/if}
{#if settingsModalView.current}<settingsModalView.current hookRuns={run.view.hookRuns} dictionary={run.dictionary} location={run.front.location} />{/if}
<ElicitationWindow />
<SkillCardsWindow {run} />
<ModuleInterfaceHost snapshot={run.modules.state} {harness} />
{#if !settings.open}<ServiceRecovery />{/if}
<TooltipLayer />
{#if run.migration.snapshot && storageMigrationView.current}
  <storageMigrationView.current state={run.migration.snapshot} computer={run.front.computer?.name} onStart={run.migration.start} onRepair={run.migration.repair} onAccept={run.migration.accept} onOpenOther={browser ? undefined : () => void switchProject("pick")} />
{:else if showOnboarding && onboardingModalView.current}
  <onboardingModalView.current dismissible={settings.onboardingOpen} onClose={() => { settings.onboardingOpen = false; }} onComplete={() => { settings.onboardingOpen = false; onboardingDone = true; focusToken += 1; }} />
{/if}
<style>
  @property --project-sidebar-reveal { syntax: "<number>"; inherits: true; initial-value: 1; }
  .atlas-head {display:flex; align-items:center; gap:8px; padding:env(safe-area-inset-top) 8px 0; color:var(--atlas); font-weight:600}
  .atlas-head button {display:grid;place-items:center;min-width:44px;height:44px;color:var(--text)}
  .atlas-head button:last-child {margin-left:auto;padding-inline:8px}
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
    grid-column: 2; grid-row: 1; position: relative;
    display: flex; flex-direction: column; min-width: 0; min-height: 0;
    margin: 0 8px 8px 0;
    border-radius: calc(12px * var(--round)); overflow: hidden;
    background: var(--bg);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.055), 0 0 0 1px var(--line);
  }
  .sidebar-hidden .workspace { margin-left: 8px; }
  .workspace-content { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; }
  .task-workspace { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; }
  /* A chat opens faster than this: only a slow connection ever dims the page and says so. */
  .workspace-content[inert] { opacity: 0.45; transition: opacity 0s 0.6s; } @keyframes opening { from { visibility: hidden; } }
  .task-loading:not(.sr-only) { animation: opening 0s 0.6s backwards; position: absolute; z-index: 10; inset: 14px 16px auto auto; max-width: calc(100% - 32px); padding: 8px 11px; border: 1px solid var(--line-strong); border-radius: calc(8px * var(--round)); background: var(--raised); color: var(--text); font-size: 13px; overflow-wrap: anywhere; }
  .work-area { display: grid; flex: 1; grid-template-columns: minmax(0, 1fr) 0; min-height: 0; min-width: 0; }
  .work-area.is-split { grid-template-columns: minmax(0, 1fr) var(--panel-w); }
  .work-area.panel-only { grid-template-columns: 0 minmax(0, 1fr); }
  .thread-surface { grid-column: 1; grid-row: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .work-area :global(.panel) { grid-column: 2; grid-row: 1; }
  @media (width < 720px) {
    .app { position: absolute; inset: 0; grid-template-columns: minmax(0, 1fr); --titlebar-h: calc(52px + env(safe-area-inset-top)); }
    .app.bare { grid-template-rows: minmax(0, 1fr); }
    .workspace, .sidebar-hidden .workspace { grid-column:2; margin:0; border-radius:0; box-shadow:none; }
    .body { grid-template-columns: 0 minmax(0, 1fr); }
    .project-sidebar {grid-column:1;flex-direction:column}
    .project-sidebar :global(.sidebar) {flex:1; min-height:0}
  }
</style>
