import type { ChatGptAccount, ChatGptWindow } from "../../../shared/chatgpt";
import { i18n, t } from "./i18n.svelte";

const DAY = 1440;
const WEEK = 7 * DAY;

/** Percent left. A window whose reset has passed counts as unused. */
export function windowLeft(window: ChatGptWindow, now: number): number {
  if (window.resetAt !== undefined && window.resetAt <= now) return 100;
  return Math.round(100 - window.usedPercent);
}

/** One line of the meter: a window and the whole percent left in it. */
export interface WindowLeft {
  minutes: number;
  left: number;
  resetAt?: number | undefined;
}

export function accountLeft(account: ChatGptAccount, now: number): WindowLeft[] {
  return account.windows.map((window) => ({ ...window, left: windowLeft(window, now) }));
}

// ponytail: estimated plan sizes in units of Plus, the same as codex-lb uses. ChatGPT reports only
// percentages; take real sizes from the usage answer if it ever carries them.
const PLAN_SIZE: Record<string, number> = {
  free: 0.15,
  prolite: 5,
  pro: 20 / 3,
  promax: 20 / 3,
  enterprise: 20 / 3,
};

/** What all accounts have left together, larger plans counting for more. */
export function poolLeft(accounts: ChatGptAccount[], now: number): WindowLeft[] {
  const sums = new Map<number, { size: number; left: number }>();
  for (const account of accounts) {
    if (account.state === "signed_out") continue;
    const size = PLAN_SIZE[account.plan] ?? 1;
    const windows = accountLeft(account, now);
    for (const { minutes, left } of windows) {
      // With the week used up, what is left of the five hours cannot be spent.
      const blocked = windows.some((other) => other.minutes > minutes && other.left <= 0);
      const sum = sums.get(minutes) ?? { size: 0, left: 0 };
      sum.size += size;
      sum.left += blocked ? 0 : left * size;
      sums.set(minutes, sum);
    }
  }
  return [...sums]
    .sort(([one], [other]) => one - other)
    .map(([minutes, { size, left }]) => ({ minutes, left: Math.round(left / size) }));
}

export function leftTone(left: number): "error" | "warning" | undefined {
  if (left <= 0) return "error";
  return left <= 20 ? "warning" : undefined;
}

/** "5h" or "5 hours": hours below a day, days from a day up. */
export function windowSpan(minutes: number, unitDisplay: "narrow" | "long"): string {
  const hours = minutes < DAY;
  return new Intl.NumberFormat(i18n.locale, {
    style: "unit",
    unit: hours ? "hour" : "day",
    unitDisplay,
  }).format(Math.round(minutes / (hours ? 60 : DAY)));
}

export function windowName(minutes: number): string {
  return minutes === WEEK ? t("Week") : windowSpan(minutes, "long");
}

/** "18:40" today, "Fri 18:40" within a week, the date after that. */
export function moment(at: number, now: number): string {
  const sameDay = new Date(at).toDateString() === new Date(now).toDateString();
  const day: Intl.DateTimeFormatOptions = sameDay
    ? {}
    : at - now < 6 * DAY * 60_000
      ? { weekday: "short" }
      : { day: "numeric", month: "short" };
  return new Intl.DateTimeFormat(i18n.locale, {
    ...day,
    hour: "numeric",
    minute: "2-digit",
  }).format(at);
}

export function resetText(at: number, now: number): string {
  const sameDay = new Date(at).toDateString() === new Date(now).toDateString();
  return t(sameDay ? "resets at {0}" : "resets on {0}", [moment(at, now)]);
}
