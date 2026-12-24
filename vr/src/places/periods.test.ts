import { expect, test } from "bun:test";
import { periodOf, shelve, whenOf } from "./periods";

const now = new Date(2026, 11, 24, 0, 30);
const back = (days: number, hour = 23) => new Date(2026, 11, 24 - days, hour);
const chat = (days: number, i: number) => ({
  id: `${days}-${i}`,
  title: "",
  running: false,
  updated: days ? back(days) : now,
});
const chats = (...counts: Array<[days: number, count: number]>) =>
  counts.flatMap(([days, count]) => Array.from({ length: count }, (_, i) => chat(days, i)));

test("a day ends at midnight, not after 24 hours, and a clock ahead is still today", () => {
  expect(periodOf(back(1), now)).toBe("Past week");
  expect(periodOf(back(6), now)).toBe("Past week");
  expect(periodOf(back(7), now)).toBe("Earlier");
  expect(periodOf(back(-1), now)).toBe("Today");
  expect(whenOf(back(1), now, "en")).toBe("yesterday");
  expect(whenOf(back(3), now, "en")).toBe("Monday");
  expect(whenOf(back(21), now, "en")).toBe("Dec 3");
  expect(whenOf(new Date(2025, 11, 3), now, "en")).toBe("Dec 3, 2025");
});

test("every shelf holds one stretch of time", () => {
  const { places, rows, used } = shelve(chats([0, 2], [2, 3], [30, 9]), now, true);
  expect(rows).toEqual(["Today", "Past week", "Earlier"]);
  expect([0, 1, 2, 3, 6, 8, 9, 12, 17].map((i) => places[i]?.id)).toEqual([
    undefined,
    "0-0",
    "0-1",
    undefined,
    "2-0",
    "2-2",
    undefined,
    "30-0",
    "30-5",
  ]);
  expect(used).toBe(11);
});

test("a long day goes on along the next shelf, and the next page starts where this one ended", () => {
  const all = chats([0, 8], [2, 9]);
  const page = shelve(all, now, true);
  expect(page.rows).toEqual(["Today", "Today", "Past week"]);
  expect(page.used).toBe(14);
  const next = shelve(all.slice(page.used), now, false);
  expect(next.rows).toEqual(["Past week", undefined, undefined]);
  expect(next.used).toBe(3);
});

test("a day without chats leaves the top shelf to the blank book", () => {
  const { rows, places } = shelve(chats([30, 1]), now, true);
  expect(rows).toEqual(["Today", "Earlier", undefined]);
  expect(places[6]?.id).toBe("30-0");
});
