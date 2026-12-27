import type { TaskFamily } from "../../task-families";
import { taskFamilies } from "../../task-families";
import type { Project, Task } from "../../types";
import type { RowSign } from "./string";

/** Where a chat sits. It moves only when its state changes, never because it was opened. */
export interface Seat {
  place: "need" | "work" | "rest";
  at: string;
  fresh: boolean;
}

export interface SeatRow {
  key: string;
  project: Project;
  family: TaskFamily;
  sign: RowSign;
}

export interface SeatPlan {
  /** Chats that wait for the person first, then the rest by time. */
  list: SeatRow[];
  /** Chats that are over: put away by hand, or quiet for a week. */
  settled: SeatRow[];
  work: SeatRow[];
}

/** What the person decided about a chat. New work in it, later than `at`, makes the decision void. */
export interface Mark {
  settled: boolean;
  at: string;
}

const QUIET_MS = 7 * 24 * 60 * 60 * 1000;

export const chatKey = (project: Project, id: string): string => `${project.id}/${id}`;

function placeOf(family: TaskFamily): Seat["place"] {
  const states = [family.task, ...family.led].map((task: Task) => task.status);
  if (states.includes("waiting")) return "need";
  return states.includes("working") || states.includes("review") ? "work" : "rest";
}

function isSettled(family: TaskFamily, mark: Mark | undefined, now: number): boolean {
  const last = [family.task, ...family.led].reduce(
    (latest, task) => Math.max(latest, Date.parse(task.updatedAt ?? "") || 0),
    0,
  );
  if (mark && Date.parse(mark.at) >= last) return mark.settled;
  return last > 0 && now - last > QUIET_MS;
}

/**
 * Seats every chat. `seats` keeps the order between calls: a chat keeps its seat while its state
 * stays the same. A chat that finished unseen is fresh until it is opened.
 */
export function seatChats(
  projects: readonly Project[],
  seats: Map<string, Seat>,
  active: string,
  searching: boolean,
  marks: Readonly<Record<string, Mark>>,
  now: number,
): SeatPlan {
  const rows: SeatRow[] = [];
  for (const project of projects) {
    for (const family of taskFamilies(project.tasks ?? [])) {
      const key = chatKey(project, family.task.id);
      const place = placeOf(family);
      const before = seats.get(key);
      const open = [family.task, ...family.led].some(
        (task) => chatKey(project, task.id) === active,
      );
      const seat =
        before?.place === place
          ? before
          : {
              place,
              at: family.task.updatedAt ?? "",
              fresh: place === "rest" && before !== undefined,
            };
      if (open) seat.fresh = false;
      seats.set(key, seat);
      const sign = place === "rest" && seat.fresh ? "fresh" : place;
      rows.push({ key, project, family, sign });
    }
  }
  const at = (row: SeatRow): string => seats.get(row.key)?.at ?? "";
  rows.sort((a, b) => at(b).localeCompare(at(a)));
  const work = rows.filter((row) => row.sign === "work");
  const need = rows.filter((row) => row.sign === "need");
  const rest = rows.filter((row) => row.sign === "rest" || row.sign === "fresh");
  const over = (row: SeatRow): boolean =>
    !searching && row.sign === "rest" && isSettled(row.family, marks[row.key], now);
  return {
    list: [...need, ...rest.filter((row) => !over(row))],
    settled: rest.filter(over),
    work,
  };
}
