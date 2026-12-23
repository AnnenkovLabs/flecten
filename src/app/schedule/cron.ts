import type { ScheduleWhen } from "../../../shared/schedule";

export interface Cron {
  minutes: number[];
  hours: number[];
  days: number[];
  months: number[];
  /** 0 is Sunday. */
  weekdays: number[];
  anyDay: boolean;
  anyWeekday: boolean;
}

const FIELDS = [
  ["minute", 0, 59],
  ["hour", 0, 23],
  ["day of month", 1, 31],
  ["month", 1, 12],
  ["day of week", 0, 7],
] as const;
/** Far enough to reach the next 29 February across a skipped leap year. */
const SEARCH_DAYS = 366 * 9;

function numbers(source: string, [name, low, high]: (typeof FIELDS)[number]): number[] {
  const fail = () =>
    new Error(
      `cron ${name} "${source}" is not valid. Use ${low}-${high}, *, lists, ranges and /steps.`,
    );
  const number = (text: string) => {
    if (!text || [...text].some((char) => !"0123456789".includes(char))) throw fail();
    return Number(text);
  };
  const found = new Set<number>();
  for (const part of source.split(",")) {
    const [range = "", step, extra] = part.split("/");
    const every = step === undefined ? 1 : number(step);
    let from: number = low;
    let to: number = high;
    if (range !== "*") {
      const [first = "", last, more] = range.split("-");
      if (more !== undefined) throw fail();
      from = number(first);
      // "5/10" runs from 5 to the end of the field.
      to = last === undefined ? (step === undefined ? from : high) : number(last);
    }
    if (extra !== undefined || every < 1 || from < low || to > high || from > to) throw fail();
    for (let value = from; value <= to; value += every) found.add(value);
  }
  return [...found].sort((a, b) => a - b);
}

export function parseCron(expression: string): Cron {
  const fields = expression.split(" ").filter(Boolean);
  if (fields.length !== 5)
    throw new Error("cron needs five fields: minute hour day-of-month month day-of-week.");
  const [minutes, hours, days, months, weekdays] = FIELDS.map((spec, index) =>
    numbers(fields[index] as string, spec),
  ) as [number[], number[], number[], number[], number[]];
  return {
    minutes,
    hours,
    days,
    months,
    weekdays: [...new Set(weekdays.map((day) => day % 7))].sort((a, b) => a - b),
    anyDay: (fields[2] as string).startsWith("*"),
    anyWeekday: (fields[4] as string).startsWith("*"),
  };
}

function onDay(cron: Cron, date: Date) {
  if (!cron.months.includes(date.getMonth() + 1)) return false;
  const day = cron.days.includes(date.getDate());
  const weekday = cron.weekdays.includes(date.getDay());
  // As in cron: when both are restricted, either one is enough.
  return cron.anyDay || cron.anyWeekday ? day && weekday : day || weekday;
}

/**
 * The first matching local time after `after`. A time skipped by the spring clock change runs
 * right after the jump; a time repeated in autumn runs once.
 */
export function nextCron(cron: Cron, after: number): number | undefined {
  const start = new Date(after);
  const [year, month, date] = [start.getFullYear(), start.getMonth(), start.getDate()];
  for (let offset = 0; offset <= SEARCH_DAYS; offset++) {
    const day = new Date(year, month, date + offset, 12);
    if (!onDay(cron, day)) continue;
    for (const hour of cron.hours)
      for (const minute of cron.minutes) {
        const time = new Date(
          day.getFullYear(),
          day.getMonth(),
          day.getDate(),
          hour,
          minute,
        ).getTime();
        if (time > after) return time;
      }
  }
  return undefined;
}

const pad = (value: number) => String(value).padStart(2, "0");

/** The step of a list that is every Nth value of a whole cycle, such as 0, 15, 30, 45. */
function stepOf(values: readonly number[], cycle: number) {
  const every = values.length > 1 ? (values[1] as number) - (values[0] as number) : cycle;
  const whole = values.length * every === cycle;
  return whole && values.every((value, index) => value === index * every) ? every : undefined;
}

export function describeCron(expression: string): ScheduleWhen {
  const cron = parseCron(expression);
  const raw: ScheduleWhen = { kind: "cron", expression };
  if (cron.months.length !== 12) return raw;
  const [hour, minute] = [cron.hours[0] as number, cron.minutes[0] as number];
  const oneMinute = cron.minutes.length === 1;
  const everyDay = cron.anyDay && cron.anyWeekday && cron.days.length === 31;
  if (oneMinute && cron.hours.length === 1) {
    const time = `${pad(hour)}:${pad(minute)}`;
    if (cron.anyDay && cron.days.length === 31) return { kind: "days", time, days: cron.weekdays };
    if (cron.anyWeekday && cron.weekdays.length === 7 && cron.days.length === 1)
      return { kind: "monthly", time, day: cron.days[0] as number };
    return raw;
  }
  if (!everyDay || cron.weekdays.length !== 7) return raw;
  if (cron.hours.length === 24) {
    if (oneMinute) return { kind: "hours", every: 1, minute };
    const every = stepOf(cron.minutes, 60);
    return every ? { kind: "minutes", every } : raw;
  }
  const every = oneMinute ? stepOf(cron.hours, 24) : undefined;
  return every ? { kind: "hours", every, minute } : raw;
}
