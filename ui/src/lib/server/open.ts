import { getDesktop } from "../desktop";

/** Opens a project of this computer or of the server; the shell reaches them differently. */
export function selectProjectAt(
  project: {
    path?: string | undefined;
    projectRoot?: string | null | undefined;
    location?: "server" | undefined;
  },
  sessionId?: string,
) {
  const desktop = getDesktop();
  if (project.location === "server" && project.path && desktop?.selectServerProject)
    return desktop.selectServerProject(project.path, sessionId);
  return desktop?.selectProject?.(project.projectRoot ?? null, sessionId);
}
