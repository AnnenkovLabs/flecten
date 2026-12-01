import { describe, expect, it } from "bun:test";
import {
  filterRecent,
  filterRecentProjects,
  type NewSessionProject,
  type NewSessionTask,
  RECENT_PROJECTS_WINDOW_DAYS,
  recentSessionProjects,
  taskAge,
} from "../../ui/src/lib/new-session";
import type { Project } from "../../ui/src/lib/types";

function task(
  id: string,
  title: string,
  project: string,
  updatedAt: string,
  status: NewSessionTask["status"] = "done",
): NewSessionTask {
  return { id, title, project, status, updatedAt };
}

describe("taskAge", () => {
  const now = new Date(2026, 9, 25, 15, 0, 0);
  const ago = (milliseconds: number): string =>
    new Date(now.getTime() - milliseconds).toISOString();

  it("uses compact relative units", () => {
    expect(taskAge(ago(20_000), now)).toBe("сейчас");
    expect(taskAge(ago(5 * 60_000), now)).toBe("5 мин");
    expect(taskAge(ago(3 * 3_600_000), now)).toBe("3 ч");
    expect(taskAge(ago(2 * 86_400_000), now)).toBe("2 д");
  });

  it("falls back to a date after a week", () => {
    expect(taskAge(new Date(2026, 9, 12, 12, 0, 0).toISOString(), now)).toBe("12 окт.");
    expect(taskAge(new Date(2025, 9, 12, 12, 0, 0).toISOString(), now)).toBe("12 окт. 2025 г.");
  });

  it("handles future and invalid values", () => {
    expect(taskAge(ago(-60_000), now)).toBe("сейчас");
    expect(taskAge("not-a-date", now)).toBe("");
  });
});

describe("filterRecent", () => {
  const tasks = [
    task("a", "Починить тесты", "Лихтенштейн", "2026-10-24T10:00:00.000Z"),
    task("b", "Добавить экран", "flecten", "2026-10-25T10:00:00.000Z"),
    task("c", "Обновить README", "flecten", "2026-10-23T10:00:00.000Z"),
  ];

  it("sorts by update time and applies the limit", () => {
    expect(filterRecent(tasks, "", 2).map((entry) => entry.id)).toEqual(["b", "a"]);
    expect(filterRecent(tasks, "", 0)).toEqual([]);
  });

  it("matches title and project without case", () => {
    expect(filterRecent(tasks, "ТЕСТЫ").map((entry) => entry.id)).toEqual(["a"]);
    expect(filterRecent(tasks, " flecten ").map((entry) => entry.id)).toEqual(["b", "c"]);
  });

  it("keeps the input order intact", () => {
    filterRecent(tasks, "", 3);
    expect(tasks.map((entry) => entry.id)).toEqual(["a", "b", "c"]);
  });

  it("puts tasks without a valid date last", () => {
    const withInvalid = [...tasks, task("d", "Без даты", "проект", "")];
    expect(filterRecent(withInvalid, "", 4).map((entry) => entry.id)).toEqual(["b", "a", "c", "d"]);
  });
});

describe("filterRecentProjects", () => {
  const now = new Date("2026-11-23T12:00:00.000Z");
  const daysAgo = (days: number): string =>
    new Date(now.getTime() - days * 86_400_000).toISOString();

  it("shows all projects visited within the last 30 days and hides older ones", () => {
    const projects: NewSessionProject[] = [
      { id: "/old", name: "old", lastOpenedAt: daysAgo(RECENT_PROJECTS_WINDOW_DAYS + 1) },
      { id: "/edge", name: "edge", lastOpenedAt: daysAgo(RECENT_PROJECTS_WINDOW_DAYS) },
      { id: "/mid", name: "mid", lastOpenedAt: daysAgo(12) },
      { id: "/fresh", name: "fresh", lastOpenedAt: daysAgo(1) },
      { id: "/unknown", name: "unknown" },
    ];

    expect(filterRecentProjects(projects, null, now).map((entry) => entry.id)).toEqual([
      "/fresh",
      "/mid",
      "/edge",
    ]);
  });

  it("always keeps the active project first even if its timestamp is missing or stale", () => {
    const projects: NewSessionProject[] = [
      { id: "/fresh", name: "fresh", lastOpenedAt: daysAgo(1) },
      { id: "/active", name: "active", lastOpenedAt: daysAgo(45) },
    ];

    expect(filterRecentProjects(projects, "/active", now).map((entry) => entry.id)).toEqual([
      "/active",
      "/fresh",
    ]);
  });

  it("excludes projectless entries and falls back to latest task activity for legacy projects", () => {
    const entries: Project[] = [
      {
        id: "/projectless",
        name: "Without a project",
        age: "",
        projectRoot: null,
        lastOpenedAt: daysAgo(0),
      },
      {
        id: "/legacy-recent",
        path: "/legacy-recent",
        projectRoot: "/legacy-recent",
        name: "legacy-recent",
        age: "",
        tasks: [
          { id: "1", title: "Old", status: "done", age: "", updatedAt: daysAgo(40) },
          { id: "2", title: "Recent", status: "done", age: "", updatedAt: daysAgo(5) },
        ],
      },
      {
        id: "/legacy-stale",
        path: "/legacy-stale",
        projectRoot: "/legacy-stale",
        name: "legacy-stale",
        age: "",
        tasks: [{ id: "3", title: "Stale", status: "done", age: "", updatedAt: daysAgo(60) }],
      },
    ];

    expect(recentSessionProjects(entries, null, now).map((entry) => entry.id)).toEqual([
      "/legacy-recent",
    ]);
  });
});
