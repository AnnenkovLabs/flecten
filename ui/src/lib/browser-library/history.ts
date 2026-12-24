import type { Visit } from "../../../../shared/browser-library";

export const startOfDay = (at: number): number => new Date(at).setHours(0, 0, 0, 0);

/** Visits arrive newest first and stay so inside their day. */
export function groupByDay(visits: readonly Visit[]): { day: number; visits: Visit[] }[] {
  const days: { day: number; visits: Visit[] }[] = [];
  for (const visit of visits) {
    const day = startOfDay(visit.at);
    const last = days.at(-1);
    if (last?.day === day) last.visits.push(visit);
    else days.push({ day, visits: [visit] });
  }
  return days;
}

export function dayKind(day: number, now: number): "today" | "yesterday" | "date" {
  if (day === startOfDay(now)) return "today";
  // By calendar, so that a day of 23 or 25 hours is still yesterday.
  const yesterday = new Date(startOfDay(now));
  yesterday.setDate(yesterday.getDate() - 1);
  return day === yesterday.getTime() ? "yesterday" : "date";
}

export type ClearPeriod = "hour" | "today" | "week" | "month" | "all";

export function clearSince(period: ClearPeriod, now: number): number {
  if (period === "all") return 0;
  if (period === "today") return startOfDay(now);
  const hours = { hour: 1, week: 7 * 24, month: 28 * 24 }[period];
  return now - hours * 3_600_000;
}

/** Only web addresses are handed to the person's own browser. */
export function webAddress(url: string): URL | undefined {
  if (!URL.canParse(url)) return undefined;
  const parsed = new URL(url);
  return parsed.protocol === "http:" || parsed.protocol === "https:" ? parsed : undefined;
}
