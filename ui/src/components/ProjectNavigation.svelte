<script lang="ts">
  import { useLines } from "../lib/lines/store.svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import { folderBrowser } from "../lib/computers/folder-browser.svelte";
  import { moves } from "../lib/computers/moves.svelte";
  import { computers } from "../lib/computers/store.svelte";
  import ComputerFolders from "./computers/ComputerFolders.svelte";
  import { placeKey } from "../lib/place";
  import { server } from "../lib/server/store.svelte";
  import type { SettingsSectionId } from "../lib/settings/sections";
  import { selectProjectAt } from "../lib/server/open";
  import { getDesktop, requestAgent } from "../lib/desktop";
  import { t } from "../lib/i18n.svelte";
  import type { RunStore } from "../lib/run.svelte";
  import { deleteTask, renameTask } from "../lib/run-tasks";
  import { toast } from "../lib/toast.svelte";
  import type { Project } from "../lib/types";
  import ProjectTrust from "./ProjectTrust.svelte";
  import { phone } from "../lib/phone.svelte";
  import { themeState } from "../lib/theme.svelte";
  import Sidebar from "./Sidebar.svelte";
  import FlexureSidebar from "./themes/flexure/FlexureSidebar.svelte";
  const lines=useLines();
  type Mode = "agent" | "ide" | "atlas";

  let { run, hidden, mode, onModeChange, onToggle, onNavigate, onSelectTask, onNewTask, twinActive, onOpenTwin, kanbanActive, onOpenKanban, reviewActive, onOpenReview, linesActive, onOpenSettings }: {
    run: RunStore; hidden: boolean; mode: Mode; onModeChange: (mode: Mode) => void; onToggle: () => void; onNavigate: () => void; onSelectTask: (id: string) => void; onNewTask: () => void;
    twinActive: boolean; onOpenTwin: () => void;
    kanbanActive: boolean; onOpenKanban: () => void;
    reviewActive: boolean; onOpenReview: () => void; linesActive: boolean;
    onOpenSettings: (section?: SettingsSectionId) => void;
  } = $props();
  let requested = $state(false);
  let dismissed = $state<string | null>(null);
  const prompt = $derived(run.info && run.info.projectRoot !== null && !lines?.inside && (requested || run.info.trustState === "unknown" && dismissed !== run.front.key));

  let cancelSelection: (() => void) | undefined;
  function cancelPending(): void {
    cancelSelection?.();
    cancelSelection = undefined;
  }
  onDestroy(cancelPending);
  onMount(() => {
    computers.local = () => run.directories.entries;
    computers.front = () => ({ location: run.front.location, cwd: run.info?.cwd, sessionId: run.sessionId(), dirty: run.ide.dirty, reload: () => void run.front.rejoin() });
    const stops = [server.connect(), computers.connect(), moves.connect()];
    return () => { for (const stop of stops) stop(); };
  });
  // The computer of the folder in front answers again: reread the open chat where it stands.
  let lost: string | undefined;
  $effect(() => {
    const away = run.front.away?.id;
    if (lost && !away && run.front.location === lost) untrack(() => run.front.rejoin());
    lost = away;
  });

  async function select(project: Project, taskId?: string, trust = false): Promise<void> {
    if (run.ide.dirty) { toast.show(t("Save or close modified files in the IDE before switching projects")); return; }
    cancelPending();
    try {
      if (!project.current) {
        const desktop=getDesktop();
        if (!desktop?.selectProject) throw new Error(t("Folder selection is available in the app"));
        // Nothing to wait for from a computer that is out of reach: the folder opens and says so.
        const offline = computers.find(project.location)?.status;
        if (offline && offline !== "online") {
          onNavigate();
          await selectProjectAt(project, taskId);
          return;
        }
        // The shell already opens a requested session on status. Only new-task and
        // trust actions need a renderer callback after the workspace is ready.
        if (taskId) {
          onNavigate();
          await selectProjectAt(project, taskId);
          return;
        }
        const ready = new Promise<boolean>((resolve, reject) => {
          const timer = setTimeout(() => reject(new Error(t("Could not open project. Select the folder again."))), 20_000);
          const stop = getDesktop()?.agent?.onEvent((event) => {
            if (event.type === "status" && placeKey(event.cwd, event.location) === project.id) resolve(true);
            if (event.type === "project.changed" && placeKey(event.cwd, event.location ?? undefined) !== project.id) resolve(false);
          });
          cancelSelection = () => { clearTimeout(timer); stop?.(); resolve(false); };
        });
        const cancel = cancelSelection;
        try {
          const [opened] = await Promise.all([ready, selectProjectAt(project)]);
          if (!opened || cancel !== cancelSelection) return;
        } finally {
          cancel?.();
          if (cancel === cancelSelection) cancelSelection = undefined;
        }
      } else if (taskId) onSelectTask(taskId);
      if (trust) requested = true;
      else if (!taskId) onNewTask();
    } catch (error) { toast.error(error instanceof Error ? error.message : String(error)); }
  }
  async function remove(project: Project): Promise<void> {
    if (!project.path) return;
    if (project.current && run.ide.dirty) { toast.show(t("Save or close modified files in the IDE before switching projects")); return; }
    try { await getDesktop()?.removeProject?.(project.path); await run.directories.refresh(); }
    catch (error) { toast.error(error instanceof Error ? error.message : String(error)); }
  }
  async function resolve(trusted: boolean): Promise<void> {
    const response = await requestAgent({ type: trusted ? "trust.accept" : "trust.reject" });
    if (response.info) run.info = response.info;
    await Promise.all([run.directories.refresh(), run.loadCommands()]);
  }
  const navigation = $derived({
    hidden, projects: run.projects, activeTask: run.activeTask,
    user: { name: run.userName, initial: run.userName.slice(0, 1).toUpperCase() },
    onRenameUser: (name: string) => run.profile.rename(name), onOpenSettings, onSelectTask, onNewTask,
    onRenameTask: (id: string, title: string) => void renameTask(run, { id, title }),
    onDeleteTask: (id: string) => void deleteTask(run, { id }),
    onSelectProject: (project: Project, taskId?: string) => void select(project, taskId),
    onRemoveProject: (project: Project) => void remove(project),
    onProjectTrust: (project: Project) => void select(project, undefined, true),
    twinActive, onOpenTwin, kanbanActive, onOpenKanban, reviewActive, onOpenReview, linesActive,
  });
  function close(): void { dismissed = run.front.key; requested = false; }
</script>

{#if themeState.current === "flexure" && !phone.current}
  <FlexureSidebar {...navigation} {mode} {onModeChange} {onToggle} opening={run.openingTask} openFile={run.ide.activePath ?? undefined} />
{:else}
  <Sidebar {...navigation} />
{/if}
{#if prompt && run.info}
  {#key run.front.key}<ProjectTrust info={run.info} computer={run.front.computer?.name} onResolve={resolve} onClose={close} />{/key}
{/if}
{#if folderBrowser.request}<ComputerFolders dirty={run.ide.dirty} />{/if}
