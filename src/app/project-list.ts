import { stat } from "node:fs/promises";
import { join } from "node:path";
import { productEnv } from "../../shared/environment.cjs";
import { LINES_HOME_DIR } from "../../shared/lines";
import { readProjectIndex, sameProjectPath } from "../../shared/project-index.cjs";
import { hasDataDirectory, migrateDataDirectory } from "../config/data-directory";
import { repositoryOf } from "../git/origin";
import { listSessions, type SessionSummary } from "../store/events/index";
import { taskOrigins } from "./line-origin";
import { linkedProjects } from "./server-commands";
import type { AppService } from "./service-types";

export function savedProjects(profile: string) {
  return { remembered: readProjectIndex(profile).projects, scratch: join(profile, "projectless") };
}

interface SavedProjectOptions {
  linesEnabled: boolean;
  current?: { cwd: string; sessions(): Promise<SessionSummary[]> };
}

/** Only remembered folders are inspected; no filesystem-wide session discovery. */
export async function savedProjectList(profile: string, options: SavedProjectOptions) {
  return folderList(profile, options);
}

async function savedSessions(root: string) {
  if (!hasDataDirectory(root)) return [];
  migrateDataDirectory(root);
  return listSessions(root);
}

async function folderList(
  profile: string | undefined,
  { linesEnabled, current }: SavedProjectOptions,
  scratchSessions?: () => Promise<SessionSummary[]>,
) {
  const { remembered, scratch } = profile
    ? savedProjects(profile)
    : { remembered: [], scratch: current?.cwd ?? "" };
  const home = profile ? join(profile, LINES_HOME_DIR) : undefined;
  const roots = [
    ...(home && linesEnabled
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
        const sessions =
          current && sameProjectPath(project.path, current.cwd)
            ? await current.sessions()
            : await savedSessions(project.path);
        return {
          ...project,
          repository: await repositoryOf(project.path),
          sessions: taskOrigins(project.path, sessions),
        };
      } catch (error) {
        return {
          ...project,
          sessions: [],
          error: error instanceof Error ? error.message : String(error),
        };
      }
    }),
  );
  const sessions = scratchSessions
    ? await scratchSessions()
    : profile
      ? await savedSessions(scratch)
      : [];
  return [
    ...projects,
    { path: scratch, projectRoot: null, name: "", trust: "trusted" as const, sessions },
  ];
}

export function withLinkedProjects<T>(
  local: T[],
  linked?: { online: boolean; projects: Record<string, unknown>[] },
) {
  const server = (linked?.projects ?? [])
    .filter((project) => project.projectRoot !== null)
    .map((project) => ({
      ...project,
      location: "server" as const,
      ...(linked?.online ? {} : { error: "The server is offline." }),
    }));
  return [...local.slice(0, -1), ...server, ...local.slice(-1)];
}

export async function projectList(app: AppService) {
  const profile = productEnv("PROFILE")?.trim();
  const info = app.info();
  const linked = await linkedProjects();
  const projects = await folderList(
    profile,
    {
      linesEnabled: !linked && app.settings().config.lines?.enabled !== false,
      current: { cwd: info.cwd, sessions: () => app.listSessions() },
    },
    info.projectRoot === null && !app.lines ? () => app.listSessions() : undefined,
  );
  return withLinkedProjects(projects, linked);
}
