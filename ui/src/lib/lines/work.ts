import type { LinesLineState, LinesTask, LinesThread } from "../../../../shared/lines";
import { linkedTask } from "./labels";

export type WorkRow = {
  id: string;
  thread?: LinesThread;
  task?: LinesTask;
  /** The person has to move next. */
  person: boolean;
};
const live: LinesTask["state"][] = ["queued", "running", "waiting_approval", "waiting_answer"];
const asking: LinesTask["state"][] = ["waiting_approval", "waiting_answer"];

/** Open threads and running tasks as one list: a thread and its task are one row, what waits on the person first. */
export function work(item: LinesLineState) {
  const row = (thread: LinesThread): WorkRow => {
    const task = thread.task && linkedTask(item.tasks, thread.task);
    return {
      id: thread.id,
      thread,
      ...(task ? { task } : {}),
      person: thread.waitingOn === "person" || (!!task && asking.includes(task.state)),
    };
  };
  const rank = ({ person, thread }: WorkRow) =>
    person ? 0 : thread?.waitingOn === "other" ? 2 : thread && !thread.waitingOn ? 3 : 1;
  const rows = [
    ...item.threads.filter((t) => t.status === "todo" || t.status === "in_progress").map(row),
    ...item.tasks
      .filter(
        (task) =>
          live.includes(task.state) &&
          !item.threads.some(
            (t) =>
              task.threadId === t.id ||
              (t.task?.sessionId === task.sessionId && t.task.project === task.project),
          ),
      )
      .map((task) => ({ id: task.sessionId, task, person: asking.includes(task.state) })),
  ].sort((a, b) => rank(a) - rank(b));
  const finished = item.threads
    .filter((t) => t.status === "done" || t.status === "cancelled")
    .map(row);
  return { rows, finished };
}

/** How many journal entries each of the last seven local days has, today last. */
export function recentDays(journal: readonly { at: string }[], now: number) {
  return Array.from({ length: 7 }, (_, i) => {
    const day = new Date(now);
    day.setDate(day.getDate() - 6 + i);
    const key = day.toDateString();
    return journal.filter((entry) => new Date(entry.at).toDateString() === key).length;
  });
}
