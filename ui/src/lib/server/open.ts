import { getDesktop } from "../desktop";

/**
 * Opens a project of this computer, of the server or of another computer; the shell reaches each
 * differently.
 */
export function selectProjectAt(
  project: {
    path?: string | undefined;
    projectRoot?: string | null | undefined;
    location?: string | undefined;
  },
  sessionId?: string,
) {
  const desktop = getDesktop();
  const { location, path } = project;
  if (!location || !path) return desktop?.selectProject?.(project.projectRoot ?? null, sessionId);
  // A folder of somewhere else must never be opened as a local one, so there is no fallback.
  if (location === "server") return desktop?.selectServerProject?.(path, sessionId);
  return desktop?.selectComputerProject?.(location, path, project.projectRoot === null, sessionId);
}
