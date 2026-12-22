import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import type { AgentInfo, AgentSessionSummary, Project, TaskStatusKind } from "../types";
import { taskStatus } from "../ui-polish";
import { projectTasks } from "./sessions";

interface ProjectWait {
  cwd: string;
  sessionId: string;
  approvals: number;
  questions: number;
}

export interface ProjectsChanged {
  type: "projects.changed";
  /** A complete, content-free snapshot. Absence means the disk index changed. */
  pending?: ProjectWait[];
}

export interface ProjectSessions {
  lines?: boolean;
  /** Where the project lives; absent for projects of this computer. */
  location?: "server";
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
  #pending = $state.raw<ProjectWait[]>([]);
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

  // Keep waits separate from disk summaries: a slow projects.list cannot erase
  // an approval, and identical session ids in different folders never collide.
  #wait(cwd: string, id: string): ProjectWait | undefined {
    return this.#pending.find((item) => item.cwd === cwd && item.sessionId === id);
  }

  waiting(pending: ProjectWait[], current: string | undefined): void {
    for (const item of pending) {
      if (item.cwd === current) continue;
      const before = this.#wait(item.cwd, item.sessionId);
      const approval = item.approvals > (before?.approvals ?? 0);
      if (!approval && item.questions <= (before?.questions ?? 0)) continue;
      const entry = this.entries.find((entry) => entry.path === item.cwd);
      const name = entry?.projectRoot === null ? t("Separate chats") : entry?.name;
      const notice = approval ? t("Awaiting approval") : t("Waiting for your answer");
      toast.show(name ? `${name}: ${notice}` : notice);
    }
    this.#pending = pending;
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
    const entries = this.#entries(info, sessions).filter((entry) => !entry.lines);
    return entries.map((entry) => {
      const current = entry.path === info?.cwd;
      const list = current && (!this.switching || sessions.length) ? sessions : entry.sessions;
      const name = entry.projectRoot === null ? t("Without a project") : entry.name;
      const group = projectTasks(
        list,
        name,
        current
          ? status
          : (session) => {
              const pending = this.#wait(entry.path, session.id);
              return taskStatus(session.stopReason, {
                running: session.running ?? false,
                interrupted: session.interrupted ?? false,
                approvals: pending ? pending.approvals + pending.questions : 0,
              });
            },
      )[0];
      return {
        ...group,
        id: entry.path,
        path: entry.path,
        projectRoot: entry.projectRoot,
        name,
        current,
        trust: entry.trust,
        ...(entry.location ? { location: entry.location } : {}),
        ...(entry.lastOpenedAt ? { lastOpenedAt: entry.lastOpenedAt } : {}),
        ...(entry.error ? { error: entry.error } : {}),
      } as Project;
    });
  }
}
