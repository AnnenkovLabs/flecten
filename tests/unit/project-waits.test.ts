import { afterEach, beforeEach, expect, test } from "bun:test";
import type { AgentInfo, AgentSessionSummary } from "../../ui/src/lib/types";
import "../helpers/svelte-runes";

const { Projects } = await import("../../ui/src/lib/run/projects.svelte");
const { toast } = await import("../../ui/src/lib/toast.svelte");
const { t } = await import("../../ui/src/lib/i18n.svelte");

function resetToasts(): void {
  toast.dispose();
  toast.items = [];
}
beforeEach(resetToasts);
afterEach(resetToasts);

const session: AgentSessionSummary = {
  id: "same-id",
  title: "Task",
  updatedAt: new Date().toISOString(),
  running: true,
};

test("parked waits survive a disk refresh and never relabel another folder's task", () => {
  const projects = new Projects();
  const active = { cwd: "/active" } as AgentInfo;
  const pending = { cwd: "/other", sessionId: session.id, approvals: 1, questions: 0 };
  const entries = [active.cwd, pending.cwd, "/scratch"].map((path) => ({
    name: path,
    path,
    projectRoot: path === "/scratch" ? null : path,
    trust: "trusted" as const,
    sessions: [session],
  }));
  projects.entries = entries;
  const statuses = () =>
    projects.groups(active, [session], () => "done").map((group) => group.tasks?.[0]?.status);
  projects.waiting([pending], active.cwd);
  projects.entries = structuredClone(entries);
  expect(statuses()).toEqual(["done", "waiting", "working"]);
  expect(toast.items.map((item) => item.text)).toEqual([`/other: ${t("Awaiting approval")}`]);

  toast.dismiss(toast.items[0]?.id ?? -1);
  projects.waiting([pending], active.cwd);
  expect(toast.items).toHaveLength(0);
  const question = { ...pending, cwd: "/scratch", approvals: 0, questions: 1 };
  projects.waiting([pending, question], active.cwd);
  expect(statuses()).toEqual(["done", "waiting", "waiting"]);
  expect(toast.items.map((item) => item.text)).toEqual([
    `${t("Separate chats")}: ${t("Waiting for your answer")}`,
  ]);

  projects.waiting([question], active.cwd);
  expect(statuses()).toEqual(["done", "working", "waiting"]);
  projects.waiting([], active.cwd);
  expect(statuses()).toEqual(["done", "working", "working"]);
});

test("parking a task already waiting in front preserves its badge without a second notice", () => {
  const projects = new Projects();
  const active = { cwd: "/active", project: "Atlas" } as AgentInfo;
  const wait = { cwd: active.cwd, sessionId: session.id, approvals: 0, questions: 1 };
  projects.waiting([wait], active.cwd);
  projects.leave(active, [session], () => true);
  projects.waiting([wait], undefined);
  expect(projects.groups(null, [], () => "review")[0]?.tasks?.[0]?.status).toBe("waiting");
  expect(toast.items).toHaveLength(0);
});
