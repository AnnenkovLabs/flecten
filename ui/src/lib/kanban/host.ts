import { getDesktop } from "../desktop";
import { t } from "../i18n.svelte";
import type { RunStore } from "../run.svelte";
import { KanbanStore } from "./store.svelte";

async function switchWorkspace(projectPath: string | null): Promise<void> {
  const desktop = getDesktop();
  if (!desktop?.selectProject) return;
  const ready = new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      stop?.();
      reject(new Error(t("Could not open project. Select the folder again.")));
    }, 20_000);
    const stop = desktop.agent?.onEvent((event) => {
      // Kanban offers folders of this computer only.
      if (event.type !== "status" || event.location) return;
      const matched = projectPath === null ? event.projectRoot === null : event.cwd === projectPath;
      if (!matched) return;
      clearTimeout(timer);
      stop?.();
      resolve();
    });
  });
  await desktop.selectProject(projectPath);
  await ready;
}

export function createKanbanRuntime(
  run: RunStore,
  onShowChat: (sessionId?: string) => void,
): KanbanStore {
  /** The folder in front, when it is on this computer. */
  const here = () => (run.info?.location ? null : run.info);
  return new KanbanStore({
    currentCwd: () => here()?.cwd ?? null,
    isProjectless: () => here()?.projectRoot === null,
    projects: () => run.projects.filter((project) => !project.location),
    isIdeDirty: () => run.ide.dirty,
    startChat: async (payload) => {
      const needsSwitch =
        payload.projectPath === null
          ? here()?.projectRoot !== null
          : here()?.cwd !== payload.projectPath;
      if (needsSwitch && getDesktop()?.selectProject) {
        await switchWorkspace(payload.projectPath);
      }
      run.newTask();
      if (payload.provider && payload.model) {
        await run.setModel(payload.provider, payload.model);
      }
      if (payload.reasoning) run.setReasoning(payload.reasoning);
      if (payload.variant) await run.setVariant(payload.variant);
      const started = run.start(
        payload.prompt,
        payload.attachments,
        payload.contexts,
        false,
        payload.inlineImages,
      );
      if (!started) return null;
      const sessionId = run.sessionId();
      onShowChat(sessionId ?? undefined);
      return sessionId;
    },
    openSession: async (projectPath, sessionId) => {
      const needsSwitch =
        projectPath === null ? here()?.projectRoot !== null : here()?.cwd !== projectPath;
      if (needsSwitch && getDesktop()?.selectProject) {
        if (run.ide.dirty) return;
        await switchWorkspace(projectPath);
      }
      onShowChat(sessionId);
    },
  });
}
