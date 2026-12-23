import { chooseProject, getDesktop } from "./desktop";
import { t } from "./i18n.svelte";
import type { Place } from "./place";
import type { RunStore } from "./run.svelte";
import { selectProjectAt } from "./server/open";
import { toast } from "./toast.svelte";

/** Opens another project, or asks for a folder; `null` leaves the project for a projectless chat. */
export async function switchProject(
  run: RunStore,
  target: string | null | "pick" | Place,
): Promise<void> {
  if (run.ide.dirty) {
    toast.show(t("Save or close modified files in the IDE before switching projects"));
    return;
  }
  const desktop = getDesktop();
  if (target === "pick" ? !desktop?.chooseProject : !desktop?.selectProject) {
    toast.show(t("Folder selection is available in the app"));
    return;
  }
  try {
    if (target === "pick") await chooseProject();
    else if (target && typeof target === "object")
      await selectProjectAt({ ...target, projectRoot: target.path });
    else await desktop?.selectProject?.(target);
  } catch (error) {
    toast.error(error instanceof Error ? error.message : String(error));
  }
}
