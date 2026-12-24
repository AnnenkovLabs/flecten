/** Which shelf a chat stands on: each shelf holds one stretch of time, the latest on top. */
import type { ChatRow } from "../client/types";
import { COLUMNS } from "./library-statics";

export type Period = "Today" | "Past week" | "Earlier";

const ROWS = 3;

/** Midnights between two moments, by the clock on the wall. */
function daysAgo(then: Date, now: Date): number {
  const day = (at: Date) => Date.UTC(at.getFullYear(), at.getMonth(), at.getDate());
  return Math.round((day(now) - day(then)) / 86_400_000);
}

export function periodOf(then: Date, now: Date): Period {
  const days = daysAgo(then, now);
  if (days < 1) return "Today";
  return days < 7 ? "Past week" : "Earlier";
}

/** When the chat was last worked on, as short as it stays clear: an hour, a weekday or a date. */
export function whenOf(then: Date, now: Date, language: string): string {
  const days = daysAgo(then, now);
  const say = (options: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat(language, options).format(then);
  if (days < 1) return say({ hour: "numeric", minute: "2-digit" });
  if (days === 1)
    return new Intl.RelativeTimeFormat(language, { numeric: "auto" }).format(-1, "day");
  if (days < 7) return say({ weekday: "long" });
  const year = then.getFullYear() === now.getFullYear() ? undefined : ("numeric" as const);
  return say({ day: "numeric", month: "short", year });
}

export interface Shelved {
  /** By place: 0 is kept for the blank book. */
  places: Array<ChatRow | undefined>;
  rows: Array<Period | undefined>;
  /** How many of the chats found a place. */
  used: number;
}

/**
 * `chats` come latest first. A stretch that ends leaves the rest of its shelf empty, and one that is
 * longer goes on along the next shelf. The top shelf of the first page is today's, even without books.
 */
export function shelve(chats: readonly ChatRow[], now: Date, first: boolean): Shelved {
  const places: Shelved["places"] = [];
  const rows: Shelved["rows"] = Array.from({ length: ROWS });
  if (first) rows[0] = "Today";
  let row = 0;
  let column = 1;
  let used = 0;
  for (const chat of chats) {
    const period = periodOf(chat.updated, now);
    if (column === COLUMNS || (rows[row] ?? period) !== period) {
      row++;
      column = 0;
    }
    if (row === ROWS) break;
    rows[row] = period;
    places[row * COLUMNS + column++] = chat;
    used++;
  }
  return { places, rows, used };
}
