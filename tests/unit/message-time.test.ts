import { afterEach, beforeEach, expect, setSystemTime, test } from "bun:test";
import { lastSentAt, messageTime, withTime } from "../../src/core/message-time";
import type { Message } from "../../src/core/types";
import { durationText, localDate, localDateTime, timeZoneLabel } from "../../src/util/local-time";

const zone = process.env.TZ;
const at = (iso: string) => Date.parse(iso);
const sent = (iso: string): Message => ({ role: "user", content: "hi", sentAt: at(iso) });

beforeEach(() => {
  process.env.TZ = "Europe/Helsinki";
});
afterEach(() => {
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
  setSystemTime();
});

test("time is written in the user's zone, across midnight and daylight saving", () => {
  const night = at("2026-12-18T23:04:28Z");
  expect(localDate(night)).toBe("2026-12-19");
  expect(localDateTime(night)).toBe("2026-12-19 01:04");
  expect(timeZoneLabel(night)).toBe("Europe/Helsinki (UTC+02:00)");
  expect(timeZoneLabel(at("2026-07-01T12:00:00Z"))).toBe("Europe/Helsinki (UTC+03:00)");
  expect(localDateTime(at("2026-12-18T22:00:00Z"))).toBe("2026-12-19 00:00");
});

test("durations name at most two neighbouring units", () => {
  expect(durationText(0)).toBe("0 seconds");
  expect(durationText(61_000)).toBe("1 minute 1 second");
  expect(durationText(3 * 86_400_000 + 5_000)).toBe("3 days");
  expect(durationText(3 * 86_400_000 + 4 * 3_600_000 + 60_000)).toBe("3 days 4 hours");
});

test("the first message carries its time and nothing about a previous one", () => {
  setSystemTime(new Date("2026-12-18T23:04:00Z"));
  expect(messageTime([])).toEqual({
    sentAt: at("2026-12-18T23:04:00Z"),
    note: "Message time: 2026-12-19 01:04 in the user's time zone, Europe/Helsinki (UTC+02:00).",
  });
});

test("a later message reports the pause, the wait in the queue and a changed date once", () => {
  setSystemTime(new Date("2026-12-18T21:30:00Z"));
  const sameDay = messageTime([sent("2026-12-18T21:00:00Z")], {
    writtenAt: at("2026-12-18T21:10:00Z"),
  }).note;
  expect(sameDay).toContain("The previous message came 30 minutes earlier.");
  expect(sameDay).toContain("It was written 20 minutes before it reached you.");
  expect(sameDay).not.toContain("The date has changed");

  // Still 18 December in UTC, already the 19th for the user.
  setSystemTime(new Date("2026-12-18T22:30:00Z"));
  const history = [sent("2026-12-18T21:30:00Z")];
  expect(messageTime(history).note).toContain(
    "The date has changed since the previous message: today is Saturday, 2026-12-19.",
  );
  history.push(sent("2026-12-18T22:30:00Z"));
  expect(messageTime(history).note).not.toContain("The date has changed");
});

test("the latest timed message wins and untimed ones are skipped", () => {
  const notice: Message = { role: "user", content: "notice", synthetic: true };
  expect(lastSentAt([sent("2026-12-01T00:00:00Z"), sent("2026-12-02T00:00:00Z"), notice])).toBe(
    at("2026-12-02T00:00:00Z"),
  );
  expect(lastSentAt([notice])).toBeUndefined();
  expect(withTime("text", undefined)).toBe("text");
});
