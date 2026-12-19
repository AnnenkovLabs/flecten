/**
 * Wall-clock text for the model. The runtime runs on the user's machine, so the system time
 * zone is the user's.
 * ponytail: a zone changed while the app is open applies after a restart; the window could
 * report its own zone if that ever matters.
 */
function zone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

function part(at: number, type: string, options: Intl.DateTimeFormatOptions): string {
  const parts = new Intl.DateTimeFormat("en-US", { timeZone: zone(), ...options }).formatToParts(
    at,
  );
  return parts.find((entry) => entry.type === type)?.value ?? "";
}

/** Calendar day, for example `2026-12-19`. */
export function localDate(at: number = Date.now()): string {
  const digits = { year: "numeric", month: "2-digit", day: "2-digit" } as const;
  return (["year", "month", "day"] as const).map((type) => part(at, type, digits)).join("-");
}

/** Calendar day with its weekday, for example `Saturday, 2026-12-19`. */
export function localDay(at: number = Date.now()): string {
  return `${part(at, "weekday", { weekday: "long" })}, ${localDate(at)}`;
}

/** Day and time to the minute, for example `2026-12-19 01:04`. */
export function localDateTime(at: number = Date.now()): string {
  const digits = { hour: "2-digit", minute: "2-digit", hourCycle: "h23" } as const;
  return `${localDate(at)} ${part(at, "hour", digits)}:${part(at, "minute", digits)}`;
}

/** Zone name with the offset in force at that moment, for example `Europe/Kyiv (UTC+02:00)`. */
export function timeZoneLabel(at: number = Date.now()): string {
  const offset = part(at, "timeZoneName", { timeZoneName: "longOffset" }).slice("GMT".length);
  return `${zone()} (UTC${offset || "+00:00"})`;
}

const UNITS = [
  ["day", 86_400_000],
  ["hour", 3_600_000],
  ["minute", 60_000],
  ["second", 1000],
] as const;

/** The two largest units, for example `3 days 4 hours`. */
export function durationText(ms: number): string {
  const words: string[] = [];
  let rest = Math.max(0, ms);
  for (const [name, size] of UNITS) {
    const count = Math.floor(rest / size);
    rest -= count * size;
    if (count > 0) words.push(`${count} ${name}${count === 1 ? "" : "s"}`);
    // A gap between units reads as precision that is not there: "3 days 5 seconds".
    if (words.length === 2 || (words.length === 1 && count === 0)) break;
  }
  return words.join(" ") || "0 seconds";
}
