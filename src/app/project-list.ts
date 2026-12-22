import { stat } from "node:fs/promises";
import { join } from "node:path";
import { productEnv } from "../../shared/environment.cjs";
import { LINES_HOME_DIR } from "../../shared/lines";
import { readProjectIndex, sameProjectPath } from "../../shared/project-index.cjs";
import { migrateDataDirectory } from "../config/data-directory";
import { listSessions } from "../store/events/index";
import { taskOrigins } from "./line-origin";
import { linkedProjects } from "./server-commands";
import type { AppService } from "./service-types";

export function savedProjects(profile: string) {
  return { remembered: readProjectIndex(profile).projects, scratch: join(profile, "projectless") };
}

/** Only remembered folders are inspected; no filesystem-wide session discovery. */
export async function projectList(app: AppService) {
  const profile = productEnv("PROFILE")?.trim();
  const info = app.info();
  const { remembered, scratch } = profile
    ? savedProjects(profile)
    : { remembered: [], scratch: info.cwd };
  const home = profile ? join(profile, LINES_HOME_DIR) : undefined;
  const linked = await linkedProjects();
  const roots = [
    ...(home && !linked && app.settings().config.lines?.enabled !== false
      ? [{ path: home, projectRoot: home, name: "Lines", lines: true, trust: "trusted" as const }]
      : []),
    ...remembered
      .filter((project) => project.path !== home)
      .map((project) => ({ ...project, projectRoot: project.path })),
  ];
  const projects = await Promise.all(
    roots.map(async (project) => {
      try {
        if (!(await stat(project.path)).isDirectory())
          throw new Error("Select the folder again to restore access.");
        migrateDataDirectory(project.path);
        const sessions = sameProjectPath(project.path, info.cwd)
          ? await app.listSessions()
          : await listSessions(project.path);
        return { ...project, sessions: taskOrigins(project.path, sessions) };
      } catch (error) {
        return {
          ...project,
          sessions: [],
          error: error instanceof Error ? error.message : String(error),
        };
      }
    }),
  );
  migrateDataDirectory(scratch);
  const sessions =
    info.projectRoot === null && !app.lines
      ? await app.listSessions()
      : profile
        ? await listSessions(scratch)
        : [];
  const server = (linked?.projects ?? [])
    .filter((project) => project.projectRoot !== null)
    .map((project) => ({
      ...project,
      location: "server" as const,
      ...(linked?.online ? {} : { error: "The server is offline." }),
    }));
  return [
    ...projects,
    ...server,
    { path: scratch, projectRoot: null, name: "", trust: "trusted" as const, sessions },
  ];
}
