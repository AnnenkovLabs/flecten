<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { isDirty } from "../../lib/ide-document";
  import { type CommandId, commandShortcut } from "../../lib/ide/commands";
  import type { EditorAction } from "../../lib/ide/editor-actions";
  import { releaseClosedModels } from "../../lib/ide/model-store";
  import { revealDockFromRight, revealWhenShown } from "../../lib/motion";
  import { headSeat, listSeat } from "../../lib/themes/flexure/guest.svelte";
  import { modLabel } from "../../lib/platform";
  import type { RunStore } from "../../lib/run.svelte";
  import { isTerminalFocused } from "../../lib/terminal/xterm-config";
  import Icon from "../Icon.svelte";
  import TerminalWorkbench from "../terminal/TerminalWorkbench.svelte";
  import Toast from "../Toast.svelte";
  import AgentChanges from "./AgentChanges.svelte";
  import AgentSidebar from "./AgentSidebar.svelte";
  import ChangeReview from "./ChangeReview.svelte";
  import type { CursorDetail } from "./CodeEditor.svelte";
  import DiscardDialog from "./DiscardDialog.svelte";
  import EditorDocument from "./EditorDocument.svelte";
  import EditorTabs from "./EditorTabs.svelte";
  import FileExplorer from "./FileExplorer.svelte";
  import FileOperation from "./FileOperation.svelte";
  import GitDiff from "./GitDiff.svelte";
  import GoToLine from "./GoToLine.svelte";
  import IdeMenu from "./IdeMenu.svelte";
  import IdeStatusBar from "./IdeStatusBar.svelte";
  import ProjectSearch from "./ProjectSearch.svelte";
  import QuickOpen from "./QuickOpen.svelte";
  import ResizeHandle from "./ResizeHandle.svelte";
  import SourceControl from "./SourceControl.svelte";
  import "./ide.css";
  import "./ide-editor.css";

  let { run, active, explorerHidden, onShowExplorer, onToggleExplorer, onShowAgent, onChooseProject, onCommand }: {
    run: RunStore; active: boolean; explorerHidden: boolean;
    onShowAgent: () => void; onCommand: (name: string, args: string) => void;
    onShowExplorer: () => void; onToggleExplorer: () => void; onChooseProject: () => void;
  } = $props();

  const ide = $derived(run.ide);
  const workspacePath = $derived(run.info?.cwd);
  let showLeft = $state(false);
  let leftTab = $state<"files" | "search" | "git" | "changes">("files");
  let agentOpen = $state(true);
  let agentFocus = $state(0);
  let reviewPath = $state<string | null>(null);
  let quickOpen = $state<"files" | "commands" | null>(null);
  let goLine = $state(false);
  let outputOpen = $state(false);
  let splitPathValue = $state<string | null>(null);
  let focused = $state<"primary" | "secondary">("primary");
  let primaryAction = $state<{ name: EditorAction; token: number } | null>(null);
  let secondaryAction = $state<{ name: EditorAction; token: number } | null>(null);
  let actionToken = 0;
  let operation = $state<{ name: "create-file" | "create-folder" | "rename" | "trash"; path: string } | null>(null);
  let line = $state(1);
  let column = $state(1);
  let selectedChars = $state(0);
  let cursors = $state(1);
  let viewportWidth = $state(1480);

  const document = $derived(ide.active);
  const secondary = $derived(ide.tabs.find((tab) => tab.path === splitPathValue));
  const target = $derived(focused === "secondary" && secondary ? secondary : document);
  const gitDiff = $derived(ide.git.diff);
  const review = $derived(run.view.thread.changeFiles.find((file) => file.path === reviewPath));
  const reviewing = $derived(!!review || !!gitDiff);
  const prefs = $derived(ide.layout.values);
  const agentWidth = $derived(Math.min(prefs.agentWidth, Math.max(300, viewportWidth - (explorerHidden ? 0 : 180) - 464)));
  const filesWidth = $derived(Math.min(prefs.filesWidth, Math.max(180, viewportWidth - (agentOpen ? agentWidth : 0) - 464)));

  /** In the sidebar of the window the files take no room from the editor. */
  const seated = $derived(listSeat.offered);
  const compactExplorer = $derived(!seated && (viewportWidth <= 700 || (agentOpen && viewportWidth <= 980)));
  const explorerVisible = $derived(seated || (!explorerHidden && (!compactExplorer || showLeft)));

  function showAgent(): void { showLeft = false; agentOpen = true; agentFocus += 1; }
  function showEditor(): void {
    showLeft = false;
    if (viewportWidth <= 700) agentOpen = false;
  }
  function outsidePanel(event: PointerEvent): void {
    if (active && compactExplorer && showLeft && event.target instanceof Element &&
        event.target.closest(".ide-main, .ide-agent")) showLeft = false;
  }
  function selectLeft(tab: "files" | "search" | "git" | "changes"): void {
    showLeft = leftTab !== tab || !explorerVisible || !compactExplorer;
    leftTab = tab;
    onShowExplorer();
    if (tab === "git") void ide.git.refresh();
    if (tab === "search" && showLeft) void tick().then(() => window.document.getElementById("project-query")?.focus());
  }
  function leftKeydown(event: KeyboardEvent): void {
    const [back, forward] = seated ? ["ArrowLeft", "ArrowRight"] : ["ArrowUp", "ArrowDown"];
    if (![back, forward, "Home", "End"].includes(event.key)) return;
    event.preventDefault(); onShowExplorer(); showLeft = true;
    const tabs = ["files", "search", "git", "changes"] as const;
    const index = tabs.indexOf(leftTab);
    leftTab = tabs[event.key === "Home" ? 0 : event.key === "End" ? 3 : (index + (event.key === forward ? 1 : 3)) % 4]!;
    if (leftTab === "git") void ide.git.refresh();
    void tick().then(() => window.document.getElementById(`ide-tab-${leftTab}`)?.focus());
  }
  function open(path: string): void { showEditor(); reviewPath = null; ide.git.diff = null; focused = "primary"; void ide.open(path); }
  function edit(name: EditorAction): void {
    const action = { name, token: ++actionToken };
    if (focused === "secondary" && secondary) secondaryAction = action; else primaryAction = action;
  }
  function execute(id: CommandId): void {
    switch (id) {
      case "new-file": operation = { name: "create-file", path: "" }; break;
      case "new-folder": operation = { name: "create-folder", path: "" }; break;
      case "open-folder": onChooseProject(); break;
      case "quick-open": quickOpen = "files"; break;
      case "palette": quickOpen = "commands"; break;
      case "save": if (target && !reviewing) void ide.save(target.path); break;
      case "save-all": void ide.saveAll(); break;
      case "reload": if (target && !reviewing) void ide.reload(target.path); break;
      case "close": if (gitDiff) ide.git.diff = null; else if (review) reviewPath = null; else if (focused === "secondary" && secondary) splitPathValue = null; else if (document) ide.close(document.path); break;
      case "close-all": ide.closeMany(ide.tabs.map((tab) => tab.path)); break;
      case "close-others": ide.closeMany(ide.tabs.filter((tab) => tab !== target).map((tab) => tab.path)); break;
      case "reopen": ide.reopen(); break;
      case "previous-tab": reviewPath = null; ide.git.diff = null; focused = "primary"; ide.cycle(-1); break;
      case "next-tab": reviewPath = null; ide.git.diff = null; focused = "primary"; ide.cycle(1); break;
      case "back": reviewPath = null; ide.git.diff = null; focused = "primary"; ide.navigate(-1); break;
      case "forward": reviewPath = null; ide.git.diff = null; focused = "primary"; ide.navigate(1); break;
      case "go-line": if (target && !reviewing) goLine = true; break;
      case "search-project": leftTab = "search"; showLeft = true; onShowExplorer(); void tick().then(() => window.document.getElementById("project-query")?.focus()); break;
      case "toggle-files":
        if (compactExplorer) { showLeft = !explorerVisible; onShowExplorer(); }
        else onToggleExplorer();
        break;
      case "toggle-agent": agentOpen ? (agentOpen = false) : showAgent(); break;
      case "toggle-terminal": outputOpen = !outputOpen; break;
      case "new-terminal": outputOpen = true; void run.terminals.create(); break;
      case "split": if (secondary) splitPathValue = null; else if (document) { splitPathValue = document.path; agentOpen = false; } break;
      case "wrap": ide.layout.set({ wrap: !prefs.wrap }); break;
      case "minimap": ide.layout.set({ minimap: !prefs.minimap }); break;
      case "font-up": ide.layout.set({ fontSize: Math.min(22, prefs.fontSize + 1) }); break;
      case "font-down": ide.layout.set({ fontSize: Math.max(11, prefs.fontSize - 1) }); break;
      case "font-reset": ide.layout.set({ fontSize: 13 }); break;
      default: if (!reviewing) edit(id);
    }
  }
  function keydown(event: KeyboardEvent): void {
    if (!active || event.defaultPrevented || window.document.querySelector('dialog[open], :popover-open:not([role="tooltip"])')) return;
    if (compactExplorer && explorerVisible && event.key === "Escape" && !event.isComposing) {
      if (event.target instanceof HTMLInputElement && event.target.value && event.target.closest(".filter")) return;
      event.preventDefault();
      showLeft = false;
      window.document.getElementById(`ide-tab-${leftTab}`)?.focus();
      return;
    }
    const command = commandShortcut(event);
    if (!command) return;
    // Never hijack native shell keybindings (Ctrl+P, Ctrl+W, Ctrl+N, Ctrl+B, Ctrl+R, etc.) while typing in a terminal.
    if (isTerminalFocused(event.target) && !["toggle-terminal", "new-terminal", "palette"].includes(command)) return;
    // Ctrl+B in the chat prompt is bold.
    if (command === "toggle-files" && event.target instanceof Element && event.target.closest(".prompt-editor")) return;
    event.preventDefault(); event.stopPropagation();
    if (event.repeat && (command === "toggle-terminal" || command === "new-terminal")) return;
    execute(command);
  }
  function cursor(nextLine: number, nextColumn: number, detail?: CursorDetail): void {
    if (target) ide.cursor = { path: target.path, line: nextLine };
    line = nextLine; column = nextColumn; selectedChars = detail?.selectedChars ?? 0; cursors = detail?.cursors ?? 1;
  }
  $effect(() => {
    if (active && workspacePath) {
      untrack(() => {
        void ide.requestRefresh();
        void ide.git.refresh();
      });
    }
  });
  $effect(() => { ide.onScreen = active; });
  $effect(() => { releaseClosedModels(ide.tabs.map((tab) => tab.path)); });
  onMount(() => {
    ide.layout.restore();
    window.addEventListener("keydown", keydown, true);
    return () => window.removeEventListener("keydown", keydown, true);
  });
</script>

<svelte:window bind:innerWidth={viewportWidth} onpointerdown={outsidePanel} />
<section class="ide" class:explorer-hidden={explorerHidden} class:is-seated={seated} class:agent-open={agentOpen} class:show-left={compactExplorer && explorerVisible} aria-label="IDE" hidden={!active} style={`--ide-files-size:${filesWidth}px;--ide-agent-size:${agentWidth}px;--ide-output-size:${prefs.outputHeight}px`}>
  <div class="ide-activity" role="tablist" aria-label={t("IDE panels")} aria-orientation={seated ? "horizontal" : "vertical"} {@attach headSeat.take}>
    {#each [{ id: "files", label: t("Files"), icon: "file" }, { id: "search", label: t("Search project"), icon: "search" }, { id: "git", label: t("Source control"), icon: "branch" }, { id: "changes", label: t("Agent changes"), icon: "spark" }] as tab}
      <button id={`ide-tab-${tab.id}`} class:changes-trigger={tab.id === "changes"} type="button" role="tab" aria-selected={leftTab === tab.id && explorerVisible} aria-controls="ide-left-panel" tabindex={leftTab === tab.id ? 0 : -1} data-tooltip={tab.label} aria-label={tab.label} onclick={() => selectLeft(tab.id as typeof leftTab)} onkeydown={leftKeydown}>
        <Icon name={tab.icon as "file" | "search" | "branch" | "spark"} size={21} />
        {#if tab.id === "changes" && run.view.thread.changeFiles.length}<span class="activity-count">{run.view.thread.changeFiles.length}</span>{:else if tab.id === "git" && (ide.git.status?.entries.length ?? 0) > 0}<span class="activity-count">{ide.git.status?.entries.length}</span>{/if}
      </button>
    {/each}
    <span class="activity-spacer"></span>
    <button type="button" aria-label={t("Command palette")} data-tooltip={t("Command palette ({0}+Shift+P)", [modLabel])} onclick={() => execute("palette")}><Icon name="terminal" size={20} /></button>
  </div>
  <div class="ide-explorer" hidden={!explorerVisible} use:revealWhenShown={explorerVisible} id="ide-left-panel" role="tabpanel" aria-labelledby={`ide-tab-${leftTab}`} {@attach listSeat.take}>
    <div class="left-surface" hidden={leftTab !== "files"}>
      {#key workspacePath}
        <FileExplorer {ide} project={run.project} onOpen={open} {onChooseProject} onOperation={(name, path) => (operation = { name, path })} />
      {/key}
    </div>
    <div class="left-surface" hidden={leftTab !== "search"}><ProjectSearch search={ide.search} onReplace={async () => { await ide.search.applyReplace(ide.tabs.filter((tab) => isDirty(tab) || tab.saving).map((tab) => tab.path)); await ide.requestRefresh(); }} onOpen={(match) => { reviewPath = null; ide.git.diff = null; showEditor(); focused = "primary"; void ide.openAt(match.path, match.line, match.column, match.length); }} /></div>
    <div class="left-surface ide-changes" hidden={leftTab !== "changes"}><AgentChanges files={run.view.thread.changeFiles} selected={reviewPath} onSelect={(path) => { reviewPath = path; ide.git.diff = null; showEditor(); }} onClose={() => (leftTab = "files")} /></div>
    <div class="left-surface" hidden={leftTab !== "git"}><SourceControl git={ide.git} onDiff={(path, staged) => { reviewPath = null; showEditor(); void ide.git.show(path, staged); }} /></div>
    <ResizeHandle value={filesWidth} min={180} max={440} initial={240} label={t("Explorer width")} onChange={(nextWidth) => ide.layout.set({ filesWidth: nextWidth })} />
  </div>
  <div class="ide-main">
    <header class="ide-toolbar">
      <IdeMenu onExecute={execute} /><span class="toolbar-spacer"></span>
      <button class="quick-trigger" type="button" aria-label={t("Open file")} data-tooltip={t("Open file ({0}+P)", [modLabel])} onclick={() => (quickOpen = "files")}><Icon name="search" size={14} /><span class="quick-long">{t("Search files or % code…")}</span><span class="quick-short">{t("Open file")}</span><kbd>{modLabel}+P</kbd></button>
      <span class="toolbar-spacer"></span>
      <button class="ide-tool" type="button" aria-label={t("Split editor")} data-tooltip={t("Split editor ({0}+\\)", [modLabel])} aria-pressed={!!secondary} disabled={!document} onclick={() => execute("split")}><Icon name="layers" size={16} /></button>
      <button class="ide-tool" type="button" aria-pressed={outputOpen} data-tooltip={t("Terminal ({0}+`)", [modLabel])} aria-label={t("Terminal")} onclick={() => execute("toggle-terminal")}><Icon name="terminal" size={16} /></button>
      <button class="ide-tool agent-trigger" class:active={agentOpen} aria-label={t("Agent")} data-tooltip={t("Agent")} type="button" aria-expanded={agentOpen} aria-controls="ide-agent" onclick={() => execute("toggle-agent")}><Icon name="panel-right" size={16} /><span>{t("Agent")}</span></button>
    </header>
    <EditorTabs {ide} {reviewing} onSelect={open} onNewFile={() => execute("new-file")} />
    <div class="editor-surface" id="ide-editor">
      {#if gitDiff}<GitDiff diff={gitDiff} onEdit={() => open(gitDiff.path)} onClose={() => (ide.git.diff = null)} />{/if}
      {#if review}<ChangeReview file={review} onEdit={() => open(review.path)} onClose={() => (reviewPath = null)} />{/if}
      <div class="editor-columns" class:is-split={!!secondary} hidden={reviewing}>
        {#if document}
          <EditorDocument {ide} {document} action={primaryAction} autofocus={active} focused={active && (focused === "primary" || !secondary)} onFocus={() => (focused = "primary")} onCursor={cursor} />
        {:else}
          <div class="ide-welcome">
            <Icon name="layers" size={32} />
            <h1>{t("Workspace")}</h1>
            <button type="button" onclick={() => execute("quick-open")}><Icon name="folder" size={16} />{t("Open file")} <kbd>{modLabel}+P</kbd></button>
            <button type="button" onclick={() => execute("new-file")}><Icon name="plus" size={16} />{t("New file")} <kbd>{modLabel}+N</kbd></button>
            <button type="button" onclick={() => execute("search-project")}><Icon name="search" size={16} />{t("Search project")} <kbd>{modLabel}+Shift+F</kbd></button>
            <button type="button" onclick={() => execute("toggle-terminal")}><Icon name="terminal" size={16} />{t("Terminal")} <kbd>{modLabel}+&#96;</kbd></button>
            <button type="button" onclick={() => execute("palette")}><Icon name="more" size={16} />{t("All commands")} <kbd>{modLabel}+Shift+P</kbd></button>
          </div>
        {/if}
        {#if secondary}<EditorDocument {ide} document={secondary} action={secondaryAction} autofocus={active} focused={active && focused === "secondary"} onFocus={() => (focused = "secondary")} onCursor={cursor} onClose={() => (splitPathValue = null)} />{/if}
      </div>
    </div>
    <!-- A command may have changed the project, and the terminal says nothing about that. -->
    <section class="ide-output" aria-label={t("Terminal and output")} hidden={!outputOpen} onfocusout={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) void ide.requestRefresh(); }}>
      <ResizeHandle value={prefs.outputHeight} min={120} max={Math.min(560, window.innerHeight * 0.65)} initial={260} label={t("Terminal height")} horizontal reverse onChange={(outputHeight) => ide.layout.set({ outputHeight })} />
      <div class="terminal-surface">
        {#if active && outputOpen}
          <TerminalWorkbench
            store={run.terminals}
            visible={true}
            commandLines={run.view.thread.terminalLines}
            showHide
            onHide={() => (outputOpen = false)}
            onOpenFile={(path, nextLine, nextColumn) => {
              reviewPath = null;
              ide.git.diff = null;
              showLeft = false;
              focused = "primary";
              void ide.openAt(path, nextLine ?? 1, nextColumn ?? 1);
            }}
          />
        {/if}
      </div>
    </section>
    {#if active}<div class="ide-toast-dock"><Toast /></div>{/if}
    <IdeStatusBar branch={run.branch} project={run.project} {target} {reviewing} {line} {column} {selectedChars} {cursors} tabSize={prefs.tabSize} wrap={prefs.wrap} onOpenGit={() => selectLeft("git")} onToggleTabSize={() => ide.layout.set({ tabSize: prefs.tabSize === 2 ? 4 : 2 })} onExecute={execute} />
  </div>
  {#if agentOpen && active}
    <div class="ide-agent" in:revealDockFromRight>
      <ResizeHandle value={prefs.agentWidth} min={300} max={600} initial={360} label={t("Agent pane width")} reverse edge="start" onChange={(nextWidth) => ide.layout.set({ agentWidth: nextWidth })} />
      <AgentSidebar {run} focusToken={agentFocus} onClose={() => (agentOpen = false)} {onShowAgent} onOpenChanges={() => { leftTab = "changes"; showLeft = true; onShowExplorer(); }} onCommand={(name, args) => { if (name === "terminal") { outputOpen = true; } else { if (name === "new" || name === "rewind") onShowAgent(); onCommand(name, args); } }} />
    </div>
  {/if}
</section>
{#if active && quickOpen}<QuickOpen files={ide.files} recent={ide.tabs.map((tab) => tab.path)} mode={quickOpen} activePath={target?.path ?? null} onOpen={open} onOpenLocation={(path, nextLine, nextColumn, length) => { reviewPath = null; ide.git.diff = null; showEditor(); focused = "primary"; void ide.openAt(path, nextLine, nextColumn, length); }} onExecute={execute} onClose={() => (quickOpen = null)} />{/if}
{#if active && goLine && target}<GoToLine {line} total={target.text.split("\n").length} onGo={(nextLine, nextColumn) => ide.locate(target!.path, nextLine, nextColumn)} onClose={() => (goLine = false)} />{/if}
{#if active && operation}<FileOperation {ide} operation={operation.name} path={operation.path} onClose={() => (operation = null)} />{/if}
{#if active && ide.pending}<DiscardDialog path={ide.pending.path} onResolve={(choice) => void ide.resolvePending(choice)} />{/if}
