import type { ScheduleWhen } from "../../../shared/schedule";
import { i18n, t } from "./i18n.svelte";

const format = (options: Intl.DateTimeFormatOptions, date: Date) =>
  new Intl.DateTimeFormat(i18n.locale, options).format(date);

const TIME = { hour: "numeric", minute: "2-digit" } as const;

export const timeText = (iso: string) => format(TIME, new Date(iso));

export const dateTimeText = (iso: string) =>
  format({ weekday: "short", month: "short", day: "numeric", ...TIME }, new Date(iso));

/** `HH:MM` as the locale writes a time of day. */
function clock(time: string) {
  const [hour = 0, minute = 0] = time.split(":").map(Number);
  return format(TIME, new Date(2023, 0, 1, hour, minute));
}

/** 1 January 2023 was a Sunday, day 0. */
const weekday = (day: number) => format({ weekday: "short" }, new Date(2023, 0, 1 + day));

export function whenText(when: ScheduleWhen): string {
  switch (when.kind) {
    case "once":
      return t("Once, {0}", [dateTimeText(when.at)]);
    case "days": {
      const time = clock(when.time);
      if (when.days.length === 7) return t("Every day at {0}", [time]);
      if (when.days.join() === "1,2,3,4,5") return t("Weekdays at {0}", [time]);
      return t("{0} at {1}", [when.days.map(weekday).join(", "), time]);
    }
    case "monthly":
      return t("Monthly on day {0} at {1}", [when.day, clock(when.time)]);
    case "minutes":
      return t("Every {0} minutes", [when.every]);
    case "hours":
      return when.every === 1
        ? t("Every hour at :{0}", [String(when.minute).padStart(2, "0")])
        : t("Every {0} hours", [when.every]);
    case "cron":
      return t("Cron {0}", [when.expression]);
  }
}
