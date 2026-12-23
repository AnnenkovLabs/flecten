import { moves } from "../computers/moves.svelte";
import { computers } from "../computers/store.svelte";
import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { placeKey } from "../place";
import { toast } from "../toast.svelte";
import type { AgentInfo, AgentSessionSummary, Project, TaskStatusKind } from "../types";
import { taskStatus } from "../ui-polish";
import { projectTasks } from "./sessions";

interface ProjectWait {
  cwd: string;
  location?: string;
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
  location?: string;
  path: string;
  projectRoot: string | null;
  name: string;
  trust: "unknown" | "trusted" | "untrusted";
  lastOpenedAt?: string;
  /** `host/owner/name` of its git origin. */
  repository?: string | null;
  sessions: AgentSessionSummary[];
  error?: string;
}

const placeOf = (entry: { path: string; location?: string }) =>
  placeKey(entry.path, entry.location);

/** Folders of the added computers, in the order of the list. */
function elsewhere(): ProjectSessions[] {
  return computers.list.flatMap((computer) =>
    (computers.known[computer.id]?.projects ?? []).map(
      (project) => ({ ...project, location: computer.id }) as unknown as ProjectSessions,
    ),
  );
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
      const here = placeKey(info.cwd, info.location);
      this.entries = this.#entries(info, sessions).map((entry) =>
        placeOf(entry) === here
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
  #wait(place: string, id: string): ProjectWait | undefined {
    return this.#pending.find(
      (item) => placeKey(item.cwd, item.location) === place && item.sessionId === id,
    );
  }

  waiting(pending: ProjectWait[], current: string | undefined): void {
    for (const item of pending) {
      const place = placeKey(item.cwd, item.location);
      // Chats of other computers are announced by the computers store, which names the computer.
      if (place === current || (item.location && item.location !== "server")) continue;
      const before = this.#wait(place, item.sessionId);
      const approval = item.approvals > (before?.approvals ?? 0);
      if (!approval && item.questions <= (before?.questions ?? 0)) continue;
      const entry = this.entries.find((entry) => placeOf(entry) === place);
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
    // A folder of another computer comes from the computers store, never from a made-up entry.
    if (this.entries.length || !info || (info.location && info.location !== "server"))
      return this.entries;
    return [
      {
        ...(info.location ? { location: info.location } : {}),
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
    const entries = [...this.#entries(info, sessions), ...elsewhere()].filter(
      (entry) => !entry.lines,
    );
    const here = info ? placeKey(info.cwd, info.location) : undefined;
    return withoutCopies(
      entries.map((entry) => {
        const place = placeOf(entry);
        const computer = computers.find(entry.location);
        const current = place === here;
        const list = current && (!this.switching || sessions.length) ? sessions : entry.sessions;
        const name = entry.projectRoot === null ? t("Without a project") : entry.name;
        const group = projectTasks(
          list,
          name,
          current
            ? status
            : (session) => {
                // A computer that is out of reach tells nothing about what runs there now.
                const doing =
                  computer?.status === "online"
                    ? computers
                        .activity(computer.id)
                        .find((item) => item.cwd === entry.path && item.sessionId === session.id)
                    : undefined;
                const pending = computer ? doing : this.#wait(place, session.id);
                return taskStatus(session.stopReason, {
                  running: (computer ? doing?.running : session.running) ?? false,
                  interrupted: session.interrupted ?? false,
                  approvals: pending ? pending.approvals + pending.questions : 0,
                });
              },
        )[0];
        const at = { location: entry.location, cwd: entry.path };
        const marks = new Map(list.map((session) => [session.id, session.moved]));
        return {
          ...group,
          tasks: (group?.tasks ?? []).map((task) => {
            const state = moves.line(at, task.id, marks.get(task.id));
            if (state?.kind === "left") return { ...task, at, moved: state.name };
            if (!state || state.kind === "failed") return { ...task, at };
            return { ...task, at, status: "working" as const };
          }),
          id: place,
          path: entry.path,
          projectRoot: entry.projectRoot,
          name,
          current,
          trust: entry.trust,
          ...(entry.location ? { location: entry.location } : {}),
          ...(entry.lastOpenedAt ? { lastOpenedAt: entry.lastOpenedAt } : {}),
          ...(entry.error ? { error: entry.error } : {}),
        } as Project;
      }),
    );
  }
}

/** A chat that left is listed once: the copy it left behind hides while another folder has it. */
function withoutCopies(projects: Project[]): Project[] {
  const present = new Set(
    projects
      .flatMap((project) => (project.tasks ?? []).filter((task) => !task.moved))
      .map((task) => task.id),
  );
  return projects.map((project) => ({
    ...project,
    tasks: (project.tasks ?? []).filter((task) => !task.moved || !present.has(task.id)),
  }));
}
