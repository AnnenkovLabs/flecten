import { z } from "zod";
import {
  type LinesDevice,
  LinesDeviceSchema,
  type LinesPresence,
  type LinesRhythm,
  type LinesSettings,
} from "../../shared/lines";
import { localDate, localDateTime } from "../util/local-time";
import { day, type Files, iso, minute } from "./files";

const Activity = z.object({ at: z.string(), device: LinesDeviceSchema });
const Checkins = z.object({
  awaySince: z.number().nullable(),
  lastWriter: LinesDeviceSchema.nullable(),
});
const clock = (at: number) => localDateTime(at).slice(-5);
function median(numbers: number[]) {
  const ordered = numbers.toSorted((a, b) => a - b);
  return Math.round(
    ((ordered[Math.floor(numbers.length / 2)] ?? 0) +
      (ordered[Math.floor((numbers.length - 1) / 2)] ?? 0)) /
      2,
  );
}
function time(offset: number) {
  const n = (offset + 720) % 1440;
  return [Math.floor(n / 60), n % 60].map((v) => String(v).padStart(2, "0")).join(":");
}
function minutes(value: string) {
  return Number(value.slice(0, 2)) * 60 + Number(value.slice(3));
}

export function rhythmOf(rows: z.infer<typeof Activity>[], now: number): LinesRhythm {
  const noon = new Date(now);
  noon.setHours(12, 0, 0, 0);
  if (+noon > now) noon.setDate(noon.getDate() - 1);
  const rests: { day: number; start: number; end: number; weight: number }[] = [];
  for (let i = 0; i < 28; i++) {
    const end = +noon;
    const weekday = noon.getDay();
    noon.setDate(noon.getDate() - 1);
    const times = rows.map((row) => Date.parse(row.at)).filter((at) => at >= +noon && at < end);
    if (!times.length) continue;
    let start = +noon,
      from = start,
      to = start;
    for (const next of [...times, end]) {
      if (next - start > to - from) {
        from = start;
        to = next;
      }
      start = next;
    }
    const offset = (at: number) => (at === end ? 1440 : (minutes(clock(at)) + 720) % 1440);
    rests.push({ day: weekday, start: offset(from), end: offset(to), weight: i < 14 ? 2 : 1 });
  }
  const days = Array.from({ length: 7 }, (_, day) => {
    const samples = rests.filter((rest) => rest.day === day);
    const weighted = samples.flatMap((rest) => (rest.weight === 2 ? [rest, rest] : [rest]));
    const from = median(weighted.map((rest) => rest.start)),
      to = median(weighted.map((rest) => rest.end));
    const known = rests.length >= 7 && samples.length > 0;
    return {
      day,
      activeDays: samples.length,
      restFrom: known ? time(from) : null,
      restTo: known ? time(to) : null,
      spreadMinutes: known
        ? median(samples.flatMap((rest) => [Math.abs(rest.start - from), Math.abs(rest.end - to)]))
        : 0,
    };
  });
  return {
    days,
    daysObserved: rests.length,
    updatedAt: iso(now),
    regular: median(days.filter((d) => d.activeDays).map((d) => d.spreadMinutes)) <= 90,
  };
}

export const deviceWords = {
  desktop: "the desktop app",
  browser: "Flecten in a browser",
  phone: "the phone",
  plugin: "a plugin",
};

export class Presence {
  private rows;
  private last;
  rhythm: LinesRhythm;
  value: LinesPresence = {
    state: "around",
    device: null,
    lastActiveAt: null,
    expectedBackAt: null,
  };
  counts;
  constructor(private files: Files) {
    this.rows = files.rows("activity.jsonl", Activity);
    this.last = this.rows.at(-1);
    this.counts = files.read("checkins.json", Checkins, {
      awaySince: null,
      lastWriter: null,
    });
    this.rhythm = rhythmOf(this.rows, Date.now());
    this.refresh();
  }

  async learn() {
    const now = Date.now();
    this.rows = this.rows.filter((row) => now - Date.parse(row.at) < 56 * day);
    this.rhythm = rhythmOf(this.rows, now);
    this.refresh();
    await Promise.all([
      this.files.log("activity.jsonl", this.rows),
      this.files.save("rhythm.json", this.rhythm),
      this.save(),
    ]);
  }

  save() {
    return this.files.save("checkins.json", this.counts);
  }

  quiet(settings: LinesSettings) {
    const hours = settings.quietHours;
    if (!hours) return false;
    const now = clock(Date.now());
    return hours.from <= hours.to
      ? now >= hours.from && now < hours.to
      : now >= hours.from || now < hours.to;
  }

  refresh() {
    const now = Date.now();
    const last = this.last ? Date.parse(this.last.at) : now - 10 * minute;
    const idle = now - last;
    let awaySince = last + 360 * minute;
    let back: number | undefined;
    for (const delta of [0, 1]) {
      const date = new Date(now);
      date.setDate(date.getDate() + delta);
      const rest = this.rhythm.days[date.getDay()];
      if (!rest?.restFrom || !rest.restTo) continue;
      const until = Date.parse(localDate(+date) + "T" + rest.restTo);
      if (until > now) back ??= until;
      if (rest.restFrom > rest.restTo) date.setDate(date.getDate() - 1);
      const start = Date.parse(localDate(+date) + "T" + rest.restFrom);
      if (this.rhythm.regular && now < until + rest.spreadMinutes * minute)
        awaySince = Math.min(
          awaySince,
          Math.max(start - rest.spreadMinutes * minute, last + 30 * minute),
        );
    }
    const state = idle < 10 * minute ? "active" : now >= awaySince ? "away" : "around";
    this.counts.awaySince = state === "away" ? (this.counts.awaySince ?? awaySince) : null;
    this.value = {
      state,
      lastActiveAt: this.last?.at ?? null,
      device: this.last?.device ?? null,
      expectedBackAt: state === "away" && back ? iso(back) : null,
    };
  }

  async record(device: LinesDevice, written: boolean) {
    this.refresh();
    const away = this.counts.awaySince;
    const now = Date.now();
    const previous = this.rows.findLast((row) => row.device === device);
    this.last = { at: iso(now), device };
    if (written) {
      this.counts.lastWriter = device;
    }
    this.refresh();
    if (!previous || now - Date.parse(previous.at) >= 5 * minute) {
      this.rows.push(this.last);
      await this.files.add("activity.jsonl", this.rows);
    }
    await this.save();
    return { returned: away !== null, digest: away !== null && now - away >= 240 * minute };
  }

  describe() {
    const { state, device, lastActiveAt, expectedBackAt } = this.value;
    if (!device || !lastActiveAt) return "No activity recorded yet.";
    const last = Date.parse(lastActiveAt);
    if (state === "active") return `Active on ${deviceWords[device]}.`;
    if (state === "around")
      return `Around, last seen ${Math.floor((Date.now() - last) / minute)} minutes ago on ${deviceWords[device]}.`;
    return `Away since ${clock(last)}${expectedBackAt ? ", usually back around " + clock(Date.parse(expectedBackAt)) : ""}.`;
  }
}
