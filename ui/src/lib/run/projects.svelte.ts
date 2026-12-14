import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import type { AgentInfo, AgentSessionSummary, Project, TaskStatusKind } from "../types";
import { taskStatus } from "../ui-polish";
import { projectTasks } from "./sessions";

export interface ProjectSessions {
  path: string;
  projectRoot: string | null;
  name: string;
  trust: "unknown" | "trusted" | "untrusted";
  lastOpenedAt?: string;
  sessions: AgentSessionSummary[];
  error?: string;
}

export class Projects {
  entries = $state<ProjectSessions[]>([]);
  #revision = 0;
  switching = $state(false);

  // Keep keyed rows mounted while the next runtime connects. A newly started chat
  // may not yet exist in the previous projects.list response.
  leave(
    info: AgentInfo | null,
    sessions: AgentSessionSummary[],
    running: (id: string) => boolean,
  ): void {
    this.#revision++;
    if (info && (!this.switching || sessions.length)) {
      this.entries = this.#entries(info, sessions).map((entry) =>
        entry.path === info.cwd
          ? {
              ...entry,
              sessions: sessions.map((session) => ({ ...session, running: running(session.id) })),
            }
          : entry,
      );
    }
    this.switching = true;
  }

  async refresh(): Promise<void> {
    const revision = ++this.#revision;
    try {
      const response = await requestAgent({ type: "projects.list" });
      if (revision === this.#revision) this.entries = response.projects ?? [];
    } catch {
      /* A disconnected sidecar is reported by the connection state. */
    }
  }
  #entries(info: AgentInfo | null, sessions: AgentSessionSummary[]): ProjectSessions[] {
    if (this.entries.length || !info) return this.entries;
    return [
      {
        path: info.cwd,
        projectRoot: info.projectRoot === undefined ? info.cwd : info.projectRoot,
        name: info.project,
        trust: info.trustState ?? "unknown",
        sessions,
      },
    ];
  }

  groups(
    info: AgentInfo | null,
    sessions: AgentSessionSummary[],
    status: (session: AgentSessionSummary) => TaskStatusKind,
  ): Project[] {
    const entries = this.#entries(info, sessions);
    return entries.map((entry) => {
      const current = entry.path === info?.cwd;
      const list = current && (!this.switching || sessions.length) ? sessions : entry.sessions;
      const name = entry.projectRoot === null ? t("Without a project") : entry.name;
      const group = projectTasks(
        list,
        name,
        current
          ? status
          : (session) =>
              taskStatus(session.stopReason, {
                running: session.running ?? false,
                interrupted: session.interrupted ?? false,
                approvals: 0,
              }),
      )[0];
      return {
        ...group,
        id: entry.path,
        path: entry.path,
        projectRoot: entry.projectRoot,
        name,
        current,
        trust: entry.trust,
        ...(entry.lastOpenedAt ? { lastOpenedAt: entry.lastOpenedAt } : {}),
        ...(entry.error ? { error: entry.error } : {}),
      } as Project;
    });
  }
}
