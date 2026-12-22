import { expect, test } from "bun:test";
import { LinesLineSchema } from "../../shared/lines";
import { templates } from "../../src/lines/templates";
import { english } from "../../ui/src/lib/i18n/catalogs";
import { clock, offset, share, shift, timeAt } from "../../ui/src/lib/lines/day-track";
import { mentionSpans } from "../../ui/src/lib/lines/role";
import { recentDays } from "../../ui/src/lib/lines/work";

test("the day track keeps a night in one stretch and stays inside the day", () => {
  expect(offset("22:00")).toBeLessThan(offset("08:00"));
  expect(clock(offset("22:07"))).toBe("22:07");
  expect(share("00:00")).toBe(0.5);
  expect([timeAt(-1), timeAt(0.5), timeAt(2)]).toEqual(["12:00", "00:00", "11:45"]);
  expect([shift("23:45", 1), shift("12:00", -1)]).toEqual(["00:00", "11:45"]);
});

test("a role shows known project paths as chips, the longest path first", () => {
  const projects = [
    { path: "/a/app", name: "app" },
    { path: "/a/app-web", name: "web" },
  ];
  const text = "Watch @/a/app-web and @/a/app, mail me@home";
  expect(mentionSpans(text, projects).map((s) => [text.slice(s.start, s.end), s.label])).toEqual([
    ["@/a/app-web", "web"],
    ["@/a/app", "app"],
  ]);
});

test("recent activity counts local days with today last", () => {
  const now = new Date(2026, 11, 21, 10).getTime();
  const at = (days: number) => ({ at: new Date(2026, 11, 21 - days, 9).toISOString() });
  expect(recentDays([at(0), at(0), at(6), at(7)], now)).toEqual([1, 0, 0, 0, 0, 0, 2]);
});

test("a line keeps the model saved before reasoning and variant could be chosen", () => {
  const model = (value: unknown) =>
    LinesLineSchema.parse({ id: "lines", name: "Lines", createdAt: "", model: value }).model;
  expect(model("fireworks/accounts/x/deepseek")).toEqual({
    provider: "fireworks",
    model: "accounts/x/deepseek",
  });
  expect(model("no-provider")).toBeNull();
  const full = { provider: "openai", model: "gpt", reasoning: "high", variant: "priority" };
  expect(model(full)).toEqual(full as never);
});

test("every template text can be shown in the interface language", () => {
  expect(templates.map((t) => t.id)).toEqual(["github", "business", "personal"]);
  for (const { name, role, watches } of templates)
    for (const text of [name, role, ...watches.map((w) => w.title)])
      expect(english).toHaveProperty([text]);
});
