import type { Task, TaskStatusKind } from "./types";

export interface TaskFamily {
  task: Task;
  led: Task[];
}

const ACTIVE: ReadonlySet<TaskStatusKind> = new Set(["working", "waiting", "error"]);

/**
 * A chat another chat started sits under the chat that leads it. `tasks` come newest first,
 * so a family takes the place of its most recently active member.
 */
export function taskFamilies(tasks: readonly Task[]): TaskFamily[] {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const rootOf = (task: Task): Task => {
    const seen = new Set([task.id]);
    let at = task;
    for (;;) {
      const lead = at.startedBy && byId.get(at.startedBy.chat);
      if (!lead) return at;
      if (seen.has(lead.id)) return task;
      seen.add(lead.id);
      at = lead;
    }
  };
  const families = new Map<string, TaskFamily>();
  for (const task of tasks) {
    const root = rootOf(task);
    let family = families.get(root.id);
    if (!family) {
      family = { task: root, led: [] };
      families.set(root.id, family);
    }
    if (task !== root) family.led.push(task);
  }
  return [...families.values()];
}

export function familyWaits(family: TaskFamily): boolean {
  return family.task.status === "waiting" || family.led.some((task) => task.status === "waiting");
}

/** A manual toggle wins; a search shows every match. */
export function familyExpanded(
  family: TaskFamily,
  activeTask: string,
  manual: boolean | undefined,
  searching: boolean,
): boolean {
  if (searching) return true;
  return manual ?? family.led.some((task) => task.id === activeTask || ACTIVE.has(task.status));
}
