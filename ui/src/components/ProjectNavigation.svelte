<script lang="ts">
  import { useLines } from "../lib/lines/store.svelte";
  import { onDestroy, onMount } from "svelte";
  import { server } from "../lib/server/store.svelte";
  import { selectProjectAt } from "../lib/server/open";
  import { getDesktop, requestAgent } from "../lib/desktop";
  import { t } from "../lib/i18n.svelte";
  import type { RunStore } from "../lib/run.svelte";
  import { deleteTask, renameTask } from "../lib/run-tasks";
  import { toast } from "../lib/toast.svelte";
  import type { Project } from "../lib/types";
  import ProjectTrust from "./ProjectTrust.svelte";
  import Sidebar from "./Sidebar.svelte";
  const lines=useLines();

  let { run, hidden, onNavigate, onSelectTask, onNewTask, twinActive, onOpenTwin, kanbanActive, onOpenKanban, reviewActive, onOpenReview, linesActive, onOpenSettings }: {
    run: RunStore; hidden: boolean; onNavigate: () => void; onSelectTask: (id: string) => void; onNewTask: () => void;
    twinActive: boolean; onOpenTwin: () => void;
    kanbanActive: boolean; onOpenKanban: () => void;
    reviewActive: boolean; onOpenReview: () => void; linesActive: boolean;
    onOpenSettings: () => void;
  } = $props();
  let requested = $state(false);
  let dismissed = $state<string | null>(null);
  const prompt = $derived(run.info && run.info.projectRoot !== null && !lines?.inside && (requested || run.info.trustState === "unknown" && dismissed !== run.info.cwd));

  let cancelSelection: (() => void) | undefined;
  function cancelPending(): void {
    cancelSelection?.();
    cancelSelection = undefined;
  }
  onDestroy(cancelPending);
  onMount(() => server.connect());

  async function select(project: Project, taskId?: string, trust = false): Promise<void> {
    if (run.ide.dirty) { toast.show(t("Save or close modified files in the IDE before switching projects")); return; }
    cancelPending();
    try {
      if (!project.current) {
        const desktop=getDesktop();
        if (!desktop?.selectProject) throw new Error(t("Folder selection is available in the app"));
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
            if (event.type === "status" && event.cwd === project.path) resolve(true);
            if (event.type === "project.changed" && event.cwd !== project.path) resolve(false);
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
  function close(): void { dismissed = run.info?.cwd ?? null; requested = false; }
</script>

<Sidebar {hidden} projects={run.projects} activeTask={run.activeTask}
  user={{ name: run.userName, initial: run.userName.slice(0, 1).toUpperCase() }}
  onRenameUser={(name) => run.profile.rename(name)} {onOpenSettings}
  {onSelectTask} {onNewTask}
  onRenameTask={(id, title) => void renameTask(run, { id, title })}
  onDeleteTask={(id) => void deleteTask(run, { id })}
  onSelectProject={(project, taskId) => void select(project, taskId)}
  onRemoveProject={(project) => void remove(project)}
  onProjectTrust={(project) => void select(project, undefined, true)}
  {twinActive} {onOpenTwin} {kanbanActive} {onOpenKanban} {reviewActive} {onOpenReview} {linesActive} />
{#if prompt && run.info}
  {#key run.info.cwd}<ProjectTrust info={run.info} onResolve={resolve} onClose={close} />{/key}
{/if}
