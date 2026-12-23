import { expect, test } from "bun:test";
import { familyExpanded, taskFamilies } from "../../ui/src/lib/task-families";
import type { Task, TaskStatusKind } from "../../ui/src/lib/types";

const task = (id: string, lead?: string, status: TaskStatusKind = "done"): Task => ({
  id,
  title: id,
  age: "",
  status,
  ...(lead ? { startedBy: { chat: lead, model: "m" } } : {}),
});

const shape = (tasks: Task[]) =>
  taskFamilies(tasks).map((family) => [family.task.id, family.led.map((led) => led.id)]);

test("led chats sit under their lead, placed by the newest member", () => {
  expect(shape([task("b", "lead"), task("other"), task("lead"), task("c", "b")])).toEqual([
    ["lead", ["b", "c"]],
    ["other", []],
  ]);
});

test("a chat without its lead, or in a cycle, is an ordinary row", () => {
  expect(shape([task("a", "gone"), task("x", "y"), task("y", "x")])).toEqual([
    ["a", []],
    ["x", []],
    ["y", []],
  ]);
});

test("a family opens for live or open chats until toggled", () => {
  const [family] = taskFamilies([task("lead"), task("a", "lead")]);
  if (!family) throw new Error("no family");
  expect(familyExpanded(family, "lead", undefined, false)).toBe(false);
  expect(familyExpanded(family, "a", undefined, false)).toBe(true);
  expect(familyExpanded(family, "a", false, false)).toBe(false);
  expect(familyExpanded(family, "", false, true)).toBe(true);
  const [busy] = taskFamilies([task("lead"), task("a", "lead", "waiting")]);
  if (!busy) throw new Error("no family");
  expect(familyExpanded(busy, "", undefined, false)).toBe(true);
});
